# Design note: occupant events, reports, the staff page and the space read

Status: both owner questions are answered (2026-12-21), at the end. Design only: nothing here is built
or measured, and every number is a starting value. Issues AIO-960,
AIO-961, AIO-962 and AIO-963, milestone v0.8 Operate. What is not marked as the owner's is the design
lead's call.

## Summary

An occupant's request is designed in [api-agent-interface.md](api-agent-interface.md), "Occupant
request actions", and [after-hours-requests.md](after-hours-requests.md). Four things around it were
missing, and this note adds them:

- **Events.** A tenant app hears what happened to its own requests and reports, without asking.
- **Reports.** An occupant can say "stuffy" or "noise". It moves no equipment and staff see it like a
  call taken on the phone.
- **The staff page.** One tab where staff see, end and send requests, and work through comfort calls.
- **The space read.** One answer to "how is my space, and when is it conditioned?", and nothing more.

## Decided before this note

| Decision | Source |
| --- | --- |
| These four pieces join v0.8 so requests work end to end | Owner, 2026-12-21, AIO-159 |
| Occupants have no accounts on the node; a tenant app is a service with a grant | Owner, 2026-12-19, AIO-18 |
| A comfort call is a record with a kind from a site-set list, a source, optional caller text, a note and a follow-up; each occupant request creates one | Owner, 2026-12-19, AIO-325 |
| The occupant reference never enters the audit trail | Owner, 2026-12-21, AIO-270 |
| An occupant who reports a problem picks from a list and adds no words of their own | Owner, 2026-12-21, AIO-961 |
| Requests and comfort calls share one tab in Operations, "Occupants" | Owner, 2026-12-21, AIO-962 |
| No agent submits, cancels or ends an occupant request of any type | Design lead, 2026-12-21, AIO-159 |

## Events

The event stream gains two topics, **occupant requests** and **comfort calls**. They are not part of
the claims topic: a claim names the writer, the point and the level, which a tenant app may not see,
and several requests can stand behind one claim.

| Topic | An event when | It carries |
| --- | --- | --- |
| Occupant requests | A request changes status | Request id, type, space, status and, for `ended`, the cause and its code; for `held_back`, the kind that has the point (a person, demand, an agent, outside); the start and end asked for and the actual ones |
| Comfort calls | A call is opened, resolved or opened again | Call id, kind, space, state, the outcome when resolved, and the request it came from |

- **One source.** The statuses and causes are the closed lists of
  [after-hours-requests.md](after-hours-requests.md). The event is written to the node's journal in the
  transaction that changes the row, so the status read and the events cannot disagree. A stream resumes
  from the last sequence number, and neither topic is ever coalesced.
- **Who sees which.** An application receives only what it sent itself, inside its present grant. A
  person or an agent with Read on the space receives all of them for that space. The filter runs in the
  node; an app that names another app's id gets the same answer as for an id that does not exist.
- **What never leaves.** No event holds the occupant reference, a person's name, caller text or a
  note. "Ended by staff" is all an app learns about who.
- **A refusal is the answer to the submit,** so it has no event.
- **Several at once.** When Stop automation ends forty requests, that is forty events. An app that
  loses its access has its stream closed; it reads the present status when it is let back in.
- **Webhooks** take both topics when they arrive (v0.9, AIO-153), in the same shape and with the same
  filter by sender.

## Comfort calls and reports

### The record

A comfort call has the id prefix `cc_`, because work items, events and the app name it. It is kept in
`kelva-schedules`, beside the request service that creates most of them.

| Field | Rule |
| --- | --- |
| Place | A space, or equipment |
| Kind | From the site's list. Shipped: too hot, too cold, draughty, stuffy, noise, other. A site may add up to 20 and hide any, and a kind in use is never deleted |
| Source | Phone, walk-in, email or tenant app |
| Sent by | The app, or the person who logged it |
| Request | The occupant request it came from, or the code that request was refused with |
| Occupant reference | Only on a report, where the call is the only row. The rules are those of a request: read by its own app and by people who may resolve calls, blanked after 13 months |
| Caller text | Typed by staff only, and read only with the Comfort calls right. Plain text, never sent off the node, never given to an agent, blanked after 1 year by default |
| Snapshot | Temperature, setpoint and what was in control when the call was opened |
| Note, follow-up time, linked work | Staff's own; none of it goes to the app |
| State | Open or resolved, with one outcome: `fixed`, `within_limits`, `needs_repair`, `no_fault_found`, or `adjusted`, which only the node sets. The app may show the outcome in its own words |

The snapshot of a value that is stale, missing or out of use says so and holds no number.

### Who creates one

- **An accepted adjustment** ("too warm") creates one call with its kind.
- **A refused adjustment** creates one too, with the refusal code: somebody was uncomfortable and got
  nothing. A call that was itself wrong creates none: scope, a bad reference, a missing key or the
  rate.
- **An after-hours request** creates none. Nobody complains, and it has its own use record (AIO-926).
- **A report** is a comfort call and nothing else.

**A call that needs nobody closes itself.** The call of an accepted adjustment is resolved as
`adjusted` when the adjustment reaches its end, if no other call of that kind came from the space in
the 7 days before. A repeat stays open for a person. Without this, staff would close a call for every
press of "too warm", and the rooms that keep complaining would be lost among them.

The request's row is in `kelva-points` and the call in `kelva-schedules`, and a crate writes only its
own tables. So the call is written right after the request, keyed by the request id, and the service's
start-up pass adds the ones a crash left out. A refused request has no row, so the call of one refused
in the moment of a crash is lost, and its audit record is what remains. There is never a second call
for one request, and a repeat of a submit with the same key adds none.

### The report type

A third kind of request type, **report**, next to adjustment and after hours. It fixes its name and
wording, where it is offered, the kinds it offers and its rate. It has no effect, no duration and no
list of points, so there is no list to accept and it cannot share a point with anything. It is still
published by the same people as the other types (Administer access), since it lets an outside app write
into the site's records.

- Submitting answers with the call id and "logged", never "on its way". The status read takes the call
  id and answers open, or resolved with the outcome.
- It is accepted while Stop automation is tripped, while the clock is not trusted and whatever the
  schedule says, because it moves nothing.
- It takes an `Idempotency-Key` like every submit. The API's cancel is refused for a report: what was
  said stays said, and staff resolve it.
- **No free text.** The app sends a kind and nothing the occupant typed (owner, 2026-12-21, AIO-961).
- **It is not an emergency line.** The type's wording has a fixed last sentence that says so, with the
  number to call that the site set. A site that set none cannot publish a report type.

**Floods.** A report counts against a rate per space, 20 an hour, and one per app, 200 an hour. Past
either it is refused with `request.rate` and the wait. The calls of refused adjustments count too, and
past the rate they are not written. Staff see open calls grouped by space and kind, with a count and
the first and last time, so twenty reports of one cold room are one line and cannot push another room
off the page. One act resolves the group, and each app hears about its own.

## The staff page

### Where it sits

Operations gains the tab **Occupants**, after Schedules, from v0.8 (owner, 2026-12-21, AIO-962). It has
two lists, Requests and Comfort calls, both scoped to the place in the rail like every Operations list.
Everybody with Read sees it. An act shows only to a person who may do it.

### Requests

| Group, in this order | What is in it |
| --- | --- |
| Access ended | Requests left by an app or a person that lost access, until somebody keeps or ends each |
| Now | `starting`, `running`, `partly` and `held_back` |
| Coming up | `waiting`, by planned start |
| Ended | The last 7 days; older ones by filter |

- **A row** says the space, the type, who sent it (the app, or the person for somebody), the end asked
  for, and the status in words: "Air on until 22:00", "Held back by an override", "One of three units
  not answering".
- **Ending one** asks for a reason and first says what will happen, from the node's plan and not from
  the page: "Air in Suite 400 stops now. AHU-2 keeps running until 22:00 for 2 other requests."
- **Ending all on a point** opens from the list or from the point's "why" panel, and names each app it
  reaches.
- **The occupant reference** shows in a row's detail, as untrusted text, only to a person who may end
  requests.
- While the page is not live no act is offered, as on every page.
- A request opens at `/occupants/oq_…` and a call at `/occupants/cc_…`.

### Asking for somebody

From the space page and from this tab, on a phone too. The person picks a type the space offers, an
end or a date, how the occupant asked (phone, walk-in, email) and, where the site keeps tenants, the
tenant (naming one that does not hold the space needs Tenant work). The plan shows the times, what
else has the point and any refusal in words. One submit makes the request and, for an adjustment,
its comfort call with that source. A report made this way is the comfort call form of AIO-331, so
there is one form and not two.

### On Now

Four rows join the "needs you" list: a request under "access ended"; an after-hours request that ended
with `could_not_start`, `lost_at_device` or `no_longer_offered` before its time, until the end that was
asked for has passed, because a tenant is waiting for air that is not coming; a booking whose space
needs its list accepted before it starts; and a comfort call follow-up that is due.

### Request types

Types and their accepted lists are part of the published site revision, so they are edited in a draft.
Their page is **Occupant requests** in Administration, Settings, beside the limits they stay within. It
shows each type, the spaces it reaches, the points of each space with their air paths, and the spaces
that are not offered, each with its reason. An Engineer edits the draft. Accepting a list and
publishing need Administer access with a fresh sign-in, and the page says who can do it to anybody who
cannot. It is an issue of its own: the staff page works with types written in the site directory.

## The space read

One operation, `spaces.summary`, for up to 50 spaces in a call. The app needs the right **Read space
summary** on each space. That right shows no point, no equipment and no other space, and Read is not
needed beside it. A space outside the grant is answered like one that does not exist.

| Field | Rule |
| --- | --- |
| Temperature | The mean of those of the space's temperature points that are good and fresh, to 0.5 °C or 1 °F, in the site's unit |
| Target | The heating and the cooling setpoint in effect. With several units, the lowest heating and the highest cooling one |
| Humidity | Where measured, to 5 % |
| Air quality | Where carbon dioxide is measured: `good`, `fair` or `poor` from a 15 minute mean. The limits between them are site settings, 800 and 1,200 ppm to start with |
| Conditioning | `on`, `reduced` (standby), `off` or `not_known`, from the occupied points of the units that feed the space: `on` if any is occupied, else `reduced` if any is in standby |
| Next change | When that changes next and to what, from the schedule and the accepted requests of the space, up to 7 days ahead. It does not say whose request it is |

- **Never a stale number.** Each value carries its age. One with no good, fresh, in-use point behind it is
  `not_known` with no number, and so is a next change while the clock is not trusted. A field the space
  has no point for is `not_measured`.
- **Nobody is counted.** Raw carbon dioxide at a fine step shows when a room fills and empties, which is
  why it is a word over 15 minutes. "Conditioning" is not called "occupied", so no reader takes it for
  presence. The read has no history and no stream topic.
- **Rate.** Each space twice a minute for each app. The answer says when to ask again.
- It names the space and nothing else: no equipment, point, controller, person or reason for a value.

## Rights

| Right | Allows | Held by | Agent |
| --- | --- | --- | --- |
| Comfort calls | Log a call, add a note, set a follow-up, resolve one or a group, open it again | Operator and up | A note, under a grant; the rest never |
| Read space summary | The space read above | Every starter role that holds Read; an application under its grant | Under a grant |

Submitting a report needs Invoke on its type, as for every request type. Over the site link a report
falls under "Occupant requests through the site link", like the other types. The space read is a read,
under the rules for reads.

## Not in the first version

- Messages to occupants. The tenant app sends those.
- Photos, ratings and surveys.
- Comfort scoring, and counts of people from sensors (AIO-57).

## Owner questions

| # | Question | Recommendation | Answer |
| --- | --- | --- | --- |
| 1 | May occupants add their own words to a report? | No, they pick a kind | As recommended, 2026-12-21, AIO-961 |
| 2 | Where do requests and comfort calls sit in the workspace? | A tab of their own in Operations, "Occupants" | As recommended, 2026-12-21, AIO-962 |

## Tests

**Events**

- Each status change of a request gives one event that equals the status read at that sequence number.
- App A never receives an event of app B in the same space, live, on resume and in the opening snapshot.
- A grant is narrowed while a stream is open; an app is disabled while a stream is open.
- Stop automation ends 40 requests: 40 events, none merged, and a slow reader is cut off with a code.
- No event of either topic holds a reference, a name, caller text or a note.

**Reports and calls**

- A report makes no claim and no write, also with Stop automation tripped and with the clock untrusted.
- One call for each accepted adjustment and each refused one, none for scope, reference, key or rate,
  and none for an after-hours request.
- A crash between the request and its call; the same submit twice.
- An adjustment that reaches its end closes its call; the second in 7 days stays open; so does one that
  ended early.
- The rate at its value and one above; 20 reports in one room and one in another: both on the first page.
- Resolving a group of calls from two apps: each hears only its own.
- A report type with no emergency number set is refused at publish. A kind in use cannot be deleted.
- A snapshot with a stale temperature holds no number. An agent's read of a call holds no caller text.
- A reference older than 13 months and a caller text older than a year are gone.

**The staff page**

- The plan's words before ending one of two overlapping requests, and before ending the last.
- A person without the right sees the lists and no act; a page that is not live offers none.
- Asking for somebody on a phone, with a refusal; the call has the source that was picked.
- Each row that joins Now appears, and leaves when its reason does.

**The space read**

- A space outside the grant and one that does not exist give the same answer.
- Each field stale, bad, missing, out of use, and with no such point in the space.
- Two sensors with one stale; two units with different setpoints; one unit on and one off.
- A next change from the schedule, from another app's booking and across a clock change.
- The answer holds no id or name of equipment, a point, a controller or a person.

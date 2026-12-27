# Design note: occupant events, reports, the staff page and the space read

Status: both owner questions are answered (2026-12-21), at the end. Design only: nothing here is built
or measured, and every number is a starting value. Issues AIO-960,
AIO-961, AIO-962 and AIO-963, milestone v0.16 Tenants (moved from v0.8, owner, 2026-12-22). Comfort calls come
earlier, in two steps ("What comes when"; owner, 2026-12-24). What is not marked as the owner's is the design
lead's call.

## Summary

An occupant's request is designed in [api-agent-interface.md](api-agent-interface.md), "Occupant
request actions", and [after-hours-requests.md](after-hours-requests.md). Four things around it were
missing, and this note adds them:

- **Events.** A tenant app hears what happened to its own requests and reports, without asking.
- **Reports.** An occupant can say "stuffy" or "noise". It moves no equipment and staff see it like a
  call taken on the phone.
- **The staff page.** One page where staff see, end and send requests, and work through comfort calls.
- **The space read.** One answer to "how is my space, and when is it conditioned?", and nothing more.

## Decided before this note

| Decision | Source |
| --- | --- |
| These four pieces join v0.8 so requests work end to end; on 2026-12-22 all request work moved to v0.16 Tenants, after the first release | Owner, 2026-12-21 and 2026-12-22, AIO-159 |
| Occupants have no accounts on the node; a tenant app is a service with a grant | Owner, 2026-12-19, AIO-18 |
| A comfort call is a record with a kind from a site-set list, a source, optional caller text, a note and a follow-up, and each adjustment creates one | Owner, 2026-12-19, decision log, "Comfort call records" (AIO-325, AIO-994) |
| A small comfort call log is part of v0.5.2 Install, so the operator of the first installed node can log a complaint | Owner, 2026-12-24, AIO-100 (built by AIO-1251 and AIO-1252) |
| An after-hours request creates none: nobody complains, and it has a use record of its own | Design lead, 2026-12-21, AIO-994 |
| The occupant reference never enters the audit trail | Owner, 2026-12-21, AIO-270 |
| An occupant who reports a problem picks from a list and adds no words of their own | Owner, 2026-12-21, AIO-961 |
| Requests and comfort calls share one tab in Operations, "Occupants" (since AIO-773 a page of Building) | Owner, 2026-12-21, AIO-962 |
| No agent submits, cancels or ends an occupant request of any type | Design lead, 2026-12-21, AIO-159 |

## Events

The event stream gains two topics, **occupant requests** and **comfort calls**. They are not part of
the claims topic: a claim names the writer, the point and the level, which a tenant app may not see,
and several requests can stand behind one claim.

| Topic | An event when | It carries |
| --- | --- | --- |
| Occupant requests | A request changes status | Request id, type, space, status and, for `ended`, the cause and its code; for `held_back`, the kind that has the point (a person, demand, an agent, outside); the start and end asked for and the actual ones |
| Comfort calls | A call is opened, resolved or opened again | Call id, kind, space, state, the outcome when resolved, and the request it came from. For a refused adjustment, the refusal code in place of a request |

The statuses and causes are the closed lists of [after-hours-requests.md](after-hours-requests.md), for
every kind of type. A refused submit has no request event, since the answer to the submit says it.

### Who receives what

- **An application** receives only what it sent itself, inside its present grant. A call that staff
  logged was sent by no app, so no app hears of it.
- **A person or an agent with Read** on the space receives all of them for that space.
- **Another app's id** is answered like an id that does not exist, for a status read and a cancel,
  for `oq_` and `cc_` alike. An id made in a span the node recorded as lost in a restore gets
  `request_lost_in_restore` whether or not the caller could have read it, so that answer tells
  nothing either.
- **What never leaves.** No event holds the occupant reference, a person's name, caller text or a
  note, and neither does the journal entry behind it, the audit trail or the log. "Ended by staff" is
  all an app learns about who.

**An app counts its own events.** The node's journal has one sequence for everything, so gaps in it
would show an app when other tenants book and end air. For these two topics each application therefore
has a number of its own, counting up over the events about its own requests and calls. It is what the
app sees in an event and in the opening snapshot, and what it resumes from. A stream that also selects
other topics has a cursor of two parts. People and agents see the journal's number. No answer of the
request, comfort call or space operations gives an application a journal number.

- **Where it is kept.** The request service has a table of its own in `kelva-schedules`: app, epoch,
  number, the request or call, the status told, and the position in the journal. The next number is the
  highest one for that app plus one, given in the transaction that writes the event. Rows go when the
  journal entries they point to go.
- **A narrowed grant can leave gaps.** An event about a space the app may no longer see keeps its number
  and is not sent. The gap says only that something happened to the app's own request.
- **A restore, a rollback or a return** takes the count back. The first start on such a store makes
  a new random epoch, which is part of the cursor. A cursor of another epoch gets `reset` and a new
  snapshot, so no number an app has seen ever stands for another event.

### When an app loses its access

| Lost | The stream | Afterwards |
| --- | --- | --- |
| The grant is narrowed | Stays open; events for what was taken away stop at once | A status read for those is answered as unknown |
| The app is disabled, or its grant is revoked or ends | Closed with a code | Nothing until it has a grant again |
| A token expires or is replaced | Closed at the token's end | The app opens it with the new token and resumes |
| The site link's setting for occupant requests is turned off, or an access window closes | Closed on that road only | Another road the app may use goes on |

An app that comes back resumes from its own number and gets what it missed about its own requests
inside its present grant, the time without access included. If the journal no longer holds it, the
node sends `reset` and a new snapshot. The snapshot holds the app's requests that are not over and its
open calls, and those that ended in the last 24 hours, 500 of each at most, newest first, and says
when there are more. The rest are read by id.

### How many, and when

**One writer.** The request service writes every event of both topics. Both begin at v0.16. Until then a
comfort call leaves its journal entries, and a page reads calls through their operations. A comfort
call's event is written in the transaction that changes the call. A request's row belongs to `kelva-points`, which journals the
change itself in the same transaction. The service writes the event right after it, in its own
transaction, together with the row of the table above.

- **The status read is always right, and an event never says something newer.** An event carries the
  status of the moment it is written, normally within a second of the change.
- **One act on many.** An override on an air handler can put 2,000 requests in `held_back`. Their events
  are not in its transaction, where they would delay a person's write. The service writes them after
  it, 100 to a transaction, and is done within 5 seconds at the design load.
- **A device that flaps** cannot fill the journal. A change among `running`, `partly` and `held_back` is
  told once it has held for 30 seconds, at most 12 times an hour for one request, with the status of
  the moment it is told. One that does not hold is not told. The hold comes first and the 5 seconds
  after it, so all of a bulk `held_back` is told within 35 seconds.
- **A start and an end are never held or merged,** `superseded` among them, and neither is a comfort
  call event. All of a bulk end is told within the 5 seconds.
- **A crash, or a service that is parked,** loses no end and leaves no app with an old status. Events
  come late while the status read stays right. When it starts, the service compares each request with
  the last status told and tells the one it has now. A start needs the service, so none happens while
  it is parked.
- A reader that falls behind is cut off with a code, as on the other journal topics.
- **Webhooks** take both topics when they arrive (v0.9, AIO-153). An endpoint has no sender, so one that
  takes these topics names an application and receives what that application's stream would. Without
  one it is refused for them.

## Comfort calls and reports

### The record

A comfort call has the id prefix `cc_`, because work items, events and the app name it. It is an
operated record: people change it in daily work, each change keeps the earlier version, and it is
never deleted. What is blanked is blanked in every version. It is kept in `kelva-schedules`, beside
the request service that creates most of them, because `kelva-points` holds only what commands a
point.

| Field | Rule |
| --- | --- |
| Place | A space, or equipment |
| Kind | From the site's list. Shipped: too hot, too cold, draughty, stuffy, noise, other. A site may add up to 20 and hide any, and a kind in use is never deleted |
| Source | Phone, walk-in, email or tenant app |
| Sent by | The app, or the person who logged it |
| Request | The occupant request it came from, or the code that request was refused with |
| Occupant reference | Only on a report, where the call is the only row. The rules are those of a request: read by its own app and by people with the Comfort calls right, blanked after 13 months |
| Caller text | Typed by staff only, and read only with the Comfort calls right. Plain text of at most 500 characters, never sent off the node, never given to an agent. Blanked after its retention, 1 year by default |
| Snapshot | Temperature, setpoint and what was in control when the call was opened. A call the start-up pass adds late says so and has none |
| Note, follow-up time, linked work | Staff's own; none of it goes to the app |
| State | Open or resolved, with one outcome: `fixed`, `within_limits`, `needs_repair`, `no_fault_found`, or `adjusted`, which only the node sets. The app may show the outcome in its own words |

The snapshot of a value that is stale, missing or out of use says so and holds no number. On a node that
commands nothing, "what was in control" says that the node does not command the equipment,
and nothing else.

### What comes when

| Release | What |
| --- | --- |
| v0.5.2 Install (AIO-1251, AIO-1252) | The record with the shipped kinds and the sources phone, walk-in and email; the snapshot; note, follow-up, resolve with an outcome, open again; the right Comfort calls; caller text and its retention; the page with the open calls and the resolved ones by filter; the calls of a space on its page, with "log a call"; the short form, a call's page, and follow-ups on Now |
| v0.8.1 Operate (AIO-325, AIO-331) | The site's own and hidden kinds, groups with their counts and one act on a group, the monthly report |
| v0.9 Notify (AIO-442, AIO-944) | Linked work, with the work items |
| v0.11 Agents | The note an agent may add |
| v0.16 Tenants | Calls from requests and reports, `adjusted`, the occupant reference and the events for apps |

Each step adds the fields it needs. A site that goes from v0.5.2 to v0.12 keeps its calls, because the one
conversion between the two carries them over (AIO-1167).

### Blanking waits for a clock that can be trusted

Blanked text is gone for good, so a wrong clock must not decide it. The guard is the one that the log
store has ([logging.md](logging.md)), and it holds for the occupant reference too.

- **Nothing is blanked for its age** while the clock is not trusted, or within 24 hours after a step of
  more than an hour.
- **A text that the node can't show to be inside its retention is not shown.** So a store that comes
  back from a backup shows no text past its retention, and the node blanks it as soon as the first rule
  lets it. While the clock is not trusted, only text typed since the node started is shown, its age
  counted on the boot clock.
- **A text typed while the clock was not trusted** counts its age from the moment the clock is trusted
  again, because the time it was written with means nothing.

### Who creates one

- **An accepted adjustment** creates one. The type names the kind it stands for: "Too warm" is a "too
  hot" call.
- **A refused adjustment** creates one when somebody was uncomfortable and got nothing: refused with
  `request_not_offered`, `request_clock_untrusted` or `request_value_unknown`, by the stop switch, or by
  a check of command authority other than the right and the scope. No other refusal does: a space
  outside the grant, a bad reference, a missing or reused key, `request_rate` or a malformed call.
- **An after-hours request** creates none.
- **A report** is a comfort call and nothing else.

**A call that needs nobody closes itself.** The call of an accepted adjustment is resolved as
`adjusted` when the adjustment runs to its end or ends with `value_moved`, if no other call of that
kind came from the space in the 7 days before. A repeat stays open for a person, and so does the
call of an adjustment that ended early for any other cause. Without this, staff would close a call
for every press of "too warm", and the rooms that keep complaining would be lost among them.

**Crashes and repeats.** The request's row is in `kelva-points`, and a crate writes only its own tables,
so the call is written right after the request, keyed by the request id. The service's start-up pass
adds the calls a crash left out, and closes those whose adjustment ran to its end meanwhile. A refused
request has no row, so its call is written before the answer, and the answer names its `cc_` id. After a
crash in between, the app's repeat finds the call. The call is keyed by the app and the
`Idempotency-Key`. The key is text the app chose, so only its digest is kept, and no event, read or
journal entry shows either. The refusal is repeated for 7 days, like every key no record holds
([api-agent-interface.md](api-agent-interface.md), "Changes"); after that the same call is judged
afresh, and a second refusal finds the first call and makes no other.

### The report type

A third kind of request type, **report**, next to adjustment and after hours. It fixes its name and
wording, where it is offered, the kinds it offers and its rate. It has no effect, no duration and no
list of points, so there is no list to accept and it cannot share a point with anything. It is still
published by the same people as the other types (Administer access), since it lets an outside app write
into the site's records.

- Submitting answers with the call id and "logged", never "on its way". The status read takes the call
  id and answers open, or resolved with the outcome.
- A kind the type does not offer is refused with `request_kind_not_offered`. A field the operation does
  not know, a text among them, makes the call malformed, and it is refused whole.
- It is accepted while Stop automation is tripped, while the clock is not trusted and whatever the
  schedule says, because it moves nothing.
- It takes an `Idempotency-Key` like every submit. The API's cancel is refused for a report with
  `request_not_cancellable`: what was said stays said, and staff resolve it.
- **No free text.** The app sends a kind and nothing the occupant typed (owner, 2026-12-21, AIO-961).
- **It is not an emergency line.** The app gets one fixed sentence with the type's wording, which
  the site cannot change: "This does not reach anyone at once. In an emergency call" and the site's
  number. A site that set no number cannot publish a report type. While one is published the number
  can be changed and not cleared; the refusal names the types that need it.

| Setting | Shipped | Range | Group |
| --- | --- | --- | --- |
| `occupants.report_rate_space`, reports an hour from one space | 20 | 1 to 100 | Command and safety |
| `occupants.report_rate_app`, reports an hour from one app | 200 | 1 to 2,000 | Command and safety |
| `occupants.emergency_number` | None | 3 to 20 characters: digits, spaces, `+`, `-`, `(` and `)` | Command and safety |
| `occupants.caller_text_retention` | 1 year | 30 days to 2 years; longer is the looser side | Access and sessions |

**Floods.** Past a rate a report is refused with `request_rate` and the wait. A type may set lower
rates, never higher ones. The hours are counted on the boot clock, so they hold while the wall clock
is not trusted. The calls of refused adjustments have a count of their own with the same limits, so
they use up nobody's reports; past it none is written. Staff see open calls grouped by space and
kind, with a count and the first and last time, so twenty reports of one cold room are one line and
cannot push another room off the page.

## The staff page

### Where it sits

Building gains the page **Occupants**, in the group “Look after” of its rail, from v0.5.2 with comfort calls (AIO-1252, then AIO-331), and
gains requests at v0.16 (AIO-962). With both it has two lists, Requests and Comfort calls, both scoped to the place in the rail like every list of Building
([operator-workspace.md](operator-workspace.md), "Where each page lives").
Everybody with Read sees it, without the fields named under "Rights". An act shows only to a person who
may do it. The page works the same with AI off.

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
- **The words stay true.** The preview is a plan from the node, and the act carries its token. If
  another request on the same point started, ended or moved meanwhile, the act is refused as a stale
  plan and the new words are shown.
- **Keep** takes a request off the "access ended" group and changes nothing else. It needs the same
  right as an end and leaves an audit record.
- **Ending all on a point** opens from the list or from the point's "why" panel, and names each app it
  reaches.
- **The occupant reference** shows in a row's detail, as untrusted text, only to a person who may end
  requests.
- While the page is not live no act is offered, as on every page.
- A request opens at `/occupants/oq_…` and a call at `/occupants/cc_…`.

### Comfort calls

Follow-ups that are due come first, then the open groups by their latest call. A follow-up leaves that
place, and Now, when it is moved or cleared or the call is resolved. Until v0.8.1 the open calls
are not grouped, and the newest come first. Resolved ones come by
filter, newest first: those of the last 30 days, or of an earlier span a person asks for, so none is out of
reach. The monthly report counts them from v0.8.1. A person can log a call, add a
note, set a follow-up, link work, resolve one or a group with an outcome, and open one again. One act
resolves a group, and each app hears about its own.

### Asking for somebody

From the space page and from this page, on a phone too. The person picks a type the space offers, an
end or a date, how the occupant asked (phone, walk-in, email) and, where the site keeps tenants, the
tenant (naming one that does not hold the space needs Tenant work). The plan shows the times, what
else has the point and any refusal in words. One submit makes the request and, for an adjustment,
its comfort call with that source. A report made this way is the comfort call form of AIO-1252, so
there is one form and not two.

### On Now

Three rows join the "needs you" list, beside the comfort call follow-ups already on it: a request
under "access ended"; an after-hours request that ended with `could_not_start`, `lost_at_device` or
`no_longer_offered` before its time, until the end that was asked for has passed, because a tenant
is waiting for air that is not coming; and a booking whose space needs its list accepted before it
starts. Each has one action: "Keep or end", "Ask again" and "Review the list".

### Request types

Types and their accepted lists are part of the published site revision, so they are edited in a draft.
Their page is **Occupant requests** in Settings, beside the limits they stay within. It
shows each type, the spaces it reaches, the points of each space with their air paths, and the spaces
that are not offered, each with its reason. An Engineer edits the draft. Accepting a list and
publishing need Administer access with a fresh sign-in, and the page says who can do it to anybody who
cannot. It is an issue of its own in v0.16 (AIO-1000): the staff page works with types written in the
site directory.

## The space read

One operation, `spaces.summary`, for up to 50 spaces in a call. The caller needs the right **Read space
summary** on each space. That right shows no point, no equipment and no other space, and Read is not
needed beside it.

| Field | Rule |
| --- | --- |
| Temperature | The mean of those of the space's temperature points that are good and fresh, to 0.5 °C or 1 °F, in the site's unit |
| Target | The heating and the cooling setpoint that is commanded on the space's own units; see below. With several units, the lowest heating and the highest cooling one |
| Humidity | Where measured, to 5 % |
| Air quality | Where carbon dioxide is measured: `good`, `fair` or `poor`, from the mean of the last whole quarter of an hour on the clock |
| Conditioning | `on`, `reduced` (standby) or `off`, from what is commanded on the space's own units; see below |
| Next change | When that changes next and to what, from the schedule and the accepted requests of the space, up to 7 days ahead. It does not say whose request it is |

### Conditioning and target never show who is there

Many controllers go to standby, and move their setpoints to a wider band, when a sensor sees nobody. A
field that followed them would tell a reader whether somebody is in a small office. So for
conditioning, target and the next change:

- **It reads the command, never the unit's answer.** The value is what the node resolves on the unit's
  occupied or mode point, and on its setpoint points: a schedule, a request, demand response or a
  person's override. The unit's own effective mode, its effective setpoint and any occupancy sensor
  are never read.
- **Nothing that may follow a sensor.** The answer is `not_known` where the value comes from a writer
  the node does not know, or from a sequence that has an occupancy sensor among its inputs.
- **Only terminal units count,** as in [schedules-calendars.md](schedules-calendars.md), "A space's
  run is read at the space". An air handler runs for others too, and would show a neighbour's
  booking.
- **A unit that feeds several spaces** gives `not_known` for all three, because another
  tenant's request may be what is on. The exception is a caller with this right on every one of them.
- **Several units:** `on` if any is commanded occupied, else `reduced` if any is commanded to standby.
- A space with no such point of its own is `not_measured`.

### What it does not give away

- **Never a stale number.** Each value carries its age. One with no good, fresh, in-use point behind it
  is `not_known` with no number, and so is a next change while the clock is not trusted. A field the
  space has no point for is `not_measured`.
- **No carbon dioxide number and no history leave the node.** The raw value at a fine step shows when a
  room fills and empties. The quarter hours are fixed, so asking more often shows no more. The limits
  are site settings: `occupants.air_good_below`, 800 ppm (700 to 1,200), and `occupants.air_poor_above`,
  1,200 ppm (1,000 to 2,000), at least 200 apart, in Command and safety. What is left is that a word
  can change when a small room fills. A site that minds leaves the field out, with
  `occupants.air_quality_shown` (on or off, on as shipped, on being the looser side; the same group).
  The quarters are those of the site's clock. While it is not trusted the field is `not_known`.
- **A space outside the grant** gets the same entry as one that does not exist: `not_found`, with the id
  that was asked for and nothing else. Entries come in the order asked, so one bad id does not fail
  the others. A call with more than 50 ids, or the same one twice, is refused whole.
- **Rate.** Each id twice a minute for each app. An id past it gets `rate` and the wait in its entry.
  Ids that do not exist are counted like the others. A count
  lasts a minute, so the table of them stays small.
- It names the space and nothing else: no equipment, point, controller, person or reason for a value,
  and it has no stream topic.

## Rights

Two rights join the register, which holds their text: **Comfort calls** and **Read space summary**
([settings-and-rights.md](settings-and-rights.md)).

| Act | Needs |
| --- | --- |
| See both lists | Read. It shows everything but the occupant reference, caller text, notes and who logged a call |
| Ask for somebody, end a request, keep one | Invoke on operator actions, which also shows a request's occupant reference |
| Log, note, follow up, resolve, open again; read caller text, notes and a call's reference | Comfort calls |
| Submit a report, as an app | Invoke on its type, as for every request type |
| The space read | Read space summary |

An agent may add a note to a call under a grant, with `kelva_note`, and it reads calls without the
fields above. No tool logs, resolves or opens a call, and none exists yet for `spaces.summary`: an
agent with Read uses the reads it has. Over the site link a report falls under "Occupant requests
through the site link", like the other types. The space read is a read, under the rules for reads.

## Operations

| Operation | For |
| --- | --- |
| `requests.types`, `requests.submit`, `requests.get`, `requests.cancel` | Apps, and staff who ask for somebody. A report goes through the same four |
| `requests.list`, `requests.plan_end`, `requests.end`, `requests.keep` | Staff |
| `comfort_calls.list`, `.get`, `.log`, `.note`, `.follow_up`, `.link`, `.resolve`, `.reopen` | Staff; `.note` for an agent too |
| `spaces.summary` | Apps, people, agents over HTTP |

## Not in the first version

- Messages to occupants. The tenant app sends those.
- Photos, ratings and surveys.
- Comfort scoring, and counts of people from sensors (AIO-57).

## Owner questions

| # | Question | Recommendation | Answer |
| --- | --- | --- | --- |
| 1 | May occupants add their own words to a report? | No, they pick a kind | As recommended, 2026-12-21, AIO-961 |
| 2 | Where do requests and comfort calls sit in the workspace? | A tab of their own in Operations, "Occupants" (since AIO-773 a page of Building) | As recommended, 2026-12-21, AIO-962 |

## Tests

**Events**

- Each start, each end with its cause and each change that holds for 30 seconds gives one event, and the
  status read at that moment or later says the same or something newer.
- App A never receives an event of app B in the same space, live, on resume and in the opening snapshot.
- App A's numbers, cursor and snapshot are the same whether app B did nothing or booked 100 times.
- App A reads and cancels app B's `oq_` and `cc_`: the answer equals the one for an id that does not
  exist, also for an id made in a span a restore lost.
- A restore to a store of an hour ago: the app's old cursor gets `reset`, and no number it saw comes
  back for another event.
- Each row of the access table with a stream open, then a resume after the lapse.
- An override over 2,000 requests: its own write stays inside the lock budget, every event arrives,
  and a crash halfway loses and repeats none. The same with the service parked for an hour. Stop
  automation ends 40 requests: 40 events.
- A device that drops and returns every 10 seconds for an hour: no event but the first steady one.
- One app's adjustment takes the place of another's: `superseded`, with nothing about the other.
- No event, journal entry, audit record or log line holds a reference, a name, caller text or a note.
- A webhook endpoint with no application is refused for these topics.

**Reports and calls**

- A report makes no claim and no write, also with Stop automation tripped and with the clock untrusted.
- Each refusal code of an adjustment, with a call or without one as the list says; none for an
  after-hours request; the same refused submit twice, again after 8 days, and
  after a crash before the answer: one call. A key with a name in it shows nowhere.
- A crash between the request and its call; an adjustment that ended while the service was down.
- An adjustment that runs to its end closes its call; the second in 7 days stays open; so does one that
  ended early.
- Each rate at its value and one above; refused adjustments leave the report count alone; 20 reports in
  one room and one in another: both on the first page.
- Resolving a group of calls from two apps: each hears only its own.
- A free text field, an unknown kind and a cancel of a report are each refused with their code.
- An agent, and a token marked as an agent's, whose grant names the report type: refused.
- A report type with no emergency number set is refused at publish, and clearing the number while one is
  published is refused. A kind in use cannot be deleted.
- A snapshot with a stale temperature holds no number. An agent's read of a call holds no caller text.
- A reference older than 13 months and a caller text past its retention are gone.
- A start with a clock a year ahead that is not trusted: nothing is blanked, however long it lasts. A step
  of two hours: nothing is blanked for 24 hours. In neither is a text past its
  retention shown. A text typed before the clock was trusted keeps its whole retention.

**The staff page**

- The plan's words before ending one of two overlapping requests, and before ending the last. The other
  one ends between the plan and the act: refused, with new words.
- A person without the right sees the lists and no act; a page that is not live offers none; the page
  with AI off.
- Asking for somebody on a phone, with a refusal; the call has the source that was picked.
- A reference with markup in it shows as plain text, and only to somebody who may end requests.
- Each row that joins Now appears, and leaves when its reason does.

**The space read**

- A space outside the grant and one that does not exist give the same entry, and count the same.
- 50 and 51 ids, one id twice, and the third call for one space inside a minute.
- Each field stale, bad, missing, out of use, and with no such point in the space.
- The unit's sensor sends it to standby while the schedule says occupied: the answer stays `on`,
  and the target stays where it was while the unit's effective setpoint moves. The same with a sequence
  that reads the sensor: `not_known` for both.
- Another tenant's booking on the same air handler, and on a shared unit: the answer shows neither.
- Two sensors with one stale; two units with different setpoints; one unit on and one off.
- A next change from the schedule, from another app's booking and across a clock change, and none while
  the clock is not trusted.
- Carbon dioxide that crosses a limit in the middle of a quarter hour, read twice in it.
- The answer holds no id or name of equipment, a point, a controller or a person.

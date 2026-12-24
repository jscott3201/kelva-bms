# Design note: after-hours requests

Status: the owner answered all four owner questions on 2026-12-21, each as recommended. Design only:
nothing here is built or measured, and every number is a starting value. Issue AIO-159,
milestone v0.15 Tenants (moved from v0.8, owner, 2026-12-22). It settles the points that [api-agent-interface.md](api-agent-interface.md),
"Kinds of request type", listed as open. What is not marked as the owner's is the design lead's
call.

## Summary

An occupant asks a tenant app for air outside working hours. The app submits one request to the
node, with a space, a start and an end. The node checks everything the request would command, keeps
the request, and holds the space, and any air handler it needs, occupied until the latest end anyone
asked for.

- **One request is one use.** It has its own start, end and status, and it can be cancelled and
  recorded on its own.
- **It commands one thing: occupied.** An after-hours type never writes a temperature, a speed or a
  valve. The controller or the sequence does the rest, as it does on a working day.
- **It always ends.** Each request, each space and each app has a limit the node enforces, whatever
  text the app sends.
- **Letting go is final.** A stop, a loss, a shutdown or a restore ends requests, and nothing brings
  one back.

## Decided before this note

| Decision | Source |
| --- | --- |
| Overlapping after-hours requests are all kept, and the air runs until the latest end | Owner, 2026-12-21, AIO-159 |
| Requests claim at the Request level (13): people, demand and agents beat them; they beat sequences and schedules | Owner, 2026-12-19, AIO-159 |
| Stop automation releases Request claims and refuses new ones | Owner, 2026-12-19, AIO-159 |
| Occupants have no accounts on the node; a tenant app is a service holding Invoke | Owner, 2026-12-19, AIO-18 |
| Requests may cross the site link under a setting of their own, off by default | Owner, 2026-12-21, AIO-51 |
| After-hours use records outlive the request and never hold the occupant reference | Owner, 2026-12-21, AIO-926 |

## What a request commands

**The occupied point, and only the value occupied.** An after-hours type names a point class, by
default the equipment's `Occupancy_Command`, and always writes occupied, through the target's state
map where it has one ([schedules-calendars.md](schedules-calendars.md), "Occupancy modes"). A type
with any other effect cannot be saved. Two requests on one point therefore never ask for different
values. A tenant who is too warm at 21:00 sends an adjustment, which works while the space is
occupied by schedule or by request.

**The space and the air handler that serves it.** Opening a zone does nothing if its fan is off. The
type is resolved the way a schedule's targets are, when a site revision is published and never when
the request arrives:

1. Each space the type covers gets the occupied points of the units that feed it.
2. Each gets the occupied point of every air handler upstream of those units, by the `feeds` relation
   with medium air. Where an air handler already follows its zones, through its controller or a
   sequence, a person marks it "follows its zones" and it is not commanded.
3. A person accepts the resolved list. A space whose air handler has neither an accepted point nor
   that mark is not offered, and the publish report says so.

An **air path** is one unit that feeds the space, with every air handler the type commands for that
unit. It is whole while the request is in place on all of its points.

| Layout | Its air paths |
| --- | --- |
| Terminal units on one air handler | One per unit, each with the air handler |
| Units on two air handlers | One per unit, each with the air handlers that feed that unit |
| An air handler that follows its zones | One per unit, the unit alone |
| A fan-coil unit, or a rooftop unit that serves one zone | One, the unit alone |

Nothing further upstream is commanded. Chillers, boilers and pumps answer the air handler's call
through their own controls, as on a working day. Other tenants' zones on the same air handler are
not opened: a request opens the asked space only.

**Accepting a list is an authority change,** because it decides what a tenant's Invoke commands. So
are a type, its limits and the mark "follows its zones". Like the allow list, they need Administer
access and a fresh sign-in; an Engineer drafts them, and an agent may draft but never publish them.
Whoever accepts confirms for each air handler that it runs safely with only one of these spaces open.
When a later revision changes a space's list, the space is not offered until somebody accepts the new
one.

**The two kinds stay apart.** No point may be on the list of an after-hours type and of an adjustment
type. A save compares the draft's types, resolved against the site revision the draft is based on. The
publish resolves again and is refused on a shared point, naming both types. A submit that would still
bring both kinds to one point is refused.

**Only points that let go.** A space is not offered if a point on its list:

- has a behaviour on loss of Hold or Safe value;
- keeps a virtual array with no relinquish default, or has the write model "none";
- has a minimum interval longer than the start limit below.

On the first two the air would go on after a stop or a loss with no request behind it and no end. The
publish report names the point and the reason. The report also names every point with no fallback on
the device, and the site's risk page lists it: if the node dies at 20:00, that point stays occupied
until the node is back ([command-authority.md](command-authority.md), "The hard stop"). Such a point is
still offered, since a schedule leaves the same value there, and accepting the list accepts it.

**All or nothing before the first write.** Every point on the list passes the full check of command
authority (allow list, test write, right, level, stop switches), and its Request slot is read, before
the first claim is placed. If one fails, or the slot holds another writer's value, the request is
refused, or ends with `could_not_start` if it was booked, and nothing is written.

**The start has an order and a limit.** A check cannot promise that a device will answer, so:

1. The zone units are written first. An air handler is claimed and written only once the unit on one
   of its paths is confirmed, unless another request already holds it. A fan never starts against
   closed zones.
2. The request is `starting` until every point is confirmed or the start limit has passed, 5 minutes
   by default. At the limit an unconfirmed point is dropped: its claim ends by the checked release and
   its second look.
3. With one whole path the request goes on, `running` or `partly`. With none it ends everywhere with
   `could_not_start` and the code of the check or the write that failed.

So a submit for now is answered "accepted, starting", never "the air is on". The app reads the status
or takes the event. A dead trunk ends the request after 5 minutes and its fan never ran.

**After the start, parts can drop.** A request ends on a point when the claim there ends early. It
goes on for the rest, with status `partly`, while it has one whole path. Below that it ends everywhere,
with the cause of the last drop, because air that cannot arrive should not be reported as running. At
any end the air handler is released first and the zone units right after, and neither release waits
for the other to be confirmed.

## Start, end and repeats

- **Start.** Now, or up to 30 days ahead (owner, 2026-12-21). A booked request holds no claim until
  its start. At its start the node checks everything again, because the grant, the model or a stop
  switch may have changed.
- **Repeats.** The node keeps none. The app sends one request per date, up to 31 in one call, each
  accepted or refused on its own. A tenant who needs air every Saturday for a year needs a schedule
  change, which staff make.
- **Start early.** A type may start the air 0 to 120 minutes before the start asked for, default 0,
  so the space is comfortable on time. The request keeps both times, as the start asked for and the planned start.
  The early minutes are air like any other: they count toward the length and the unbroken time below.
  The list of request types gives the longest use an app may ask for with them taken off.
- **Times are instants.** The app sends RFC 3339 instants, and the node keeps UTC. "Until 22:00" is
  turned into an instant by the app, in the site's time zone, which the list of request types
  returns. A clock change moves nothing.
- **Late arrival.** The node's clock decides. A request whose end has passed is refused. One whose
  start has passed starts now if at least 30 minutes are left, and is refused as too short otherwise.
- **Working hours.** A request may overlap scheduled occupied time. It changes nothing then, and the
  use record counts only the time outside the base schedule, which is the schedule without its one-off
  changes.
- **Stop automation.** While it is tripped every new request is refused, bookings included. Requests
  already waiting are kept. One whose start falls while it is tripped ends at that start with
  `stop_automation`; the later ones start after the reset.
- **Adjustments.** A "too warm" accepted while the schedule says unoccupied ends no later than the
  latest after-hours request in place in its space at that moment, so it does not outlive the air it
  was about.

## Limits

The occupant reference is text the app chooses, so no limit rests on it alone.

| Limit | Default | Range | Refusal code |
| --- | --- | --- | --- |
| Length of one request, early start included | 12 hours | 30 minutes to 24 hours; the shortest is 30 minutes, fixed | `request_too_long`, `request_too_short` |
| Unbroken after-hours time in one space, over all requests from all apps; a gap of 60 minutes or more breaks it, and so does time the base schedule says is occupied | 24 hours | 4 to 72 hours | `request_run_limit`, with the latest end that would be accepted |
| Booked ahead, to the start asked for | 30 days | 0 to 30 days (the owner's 30 is the ceiling) | `request_too_far_ahead` |
| Requests waiting or running per space | 40 | 1 to 100 | `request_space_full` |
| Requests waiting or running per app; staff count together as one app | 500 | 1 to 2,000 | `request_app_full` |
| Requests waiting or running on one point | 2,000 | Fixed: a bound on work, not a share | `request_point_full` |
| New requests per space per hour | 40, so a month of bookings fits | 1 to 100 | `request_rate`, with the wait |
| Start limit | 5 minutes | 1 to 15 minutes | None: the cause is `could_not_start` |

A request is also refused with `request_end_in_past`, `request_after_grant`, `request_not_offered` (the
space or the type), `request_reference_invalid`, `request_clock_untrusted`, `request_value_unknown` (an
adjustment whose value beneath is stale, bad or missing, so its bound cannot be measured), or the code
of the command authority check that failed.

The limits are site settings in the Command and safety group; a request type may set a lower value,
never a higher one.

A request past a limit is refused whole and never shortened, so nobody is told 22:00 and gets 20:00.
Longer use is a one-off change to the schedule, made by staff, which may name the tenant.

The space limit is the one that stops two apps from holding the air on by taking turns. It counts
per space, not per air handler, so one busy tenant cannot use up a neighbour's hours. It counts what
was asked, or what ran where a request ended early. It is checked at the submit and not again at the
start, so a later change of the schedule never takes back an accepted request. Where no node schedule
covers the space, only a gap breaks the time.

Moving a claim's end later raises authority. It takes the durable commit and its audit record first,
stays inside the app's grant, and sends nothing to the device. A submit may not ask for an end after
the end of the grant it is sent under.

## Cancelling and ending

| Who | May end |
| --- | --- |
| The app that submitted it | Its own requests, inside its own spaces. Another app's request is answered like an id that does not exist |
| An operator or above, with Invoke on operator actions | Any request, or at once every running and waiting request that holds a chosen point, with a reason. The app hears "ended by staff", never who |
| An agent, or a token marked as an agent's | None. No agent submits, cancels or ends a request, for every request type and whatever the grant says, and the node offers no proposal for it either. So no Request claim ever stands behind an agent, and Stop agents has none to release |

- A claim at a stronger level (a person, demand response, an agent) only shadows the Request claim.
  The requests stay, their ends do not move, and they are in control again if the stronger claim ends
  first. So an operator who wants the air off for an hour overrides the point.
- The last cancel on a point releases the claim by the checked release: only if the slot still holds
  the node's value, then read back.

**When the app loses its access,** the air it already booked keeps its times, and staff get a list
(owner, 2026-12-21). The air was promised to
the tenant, the claim belongs to the request service, and cutting access never changes equipment by
itself ([command-authority.md](command-authority.md), "By failure").

| Lost | New requests | Accepted requests |
| --- | --- | --- |
| The app is disabled, or its grant is revoked, ended early or narrowed so that it no longer holds the space or the type | Refused | Keep their times, waiting and running |
| The setting "Occupant requests through the site link" is turned off, or the remote flag leaves the grant, by a person or at the flag's own end | Refused from that road | Keep their times |
| An access window closes by itself | Refused from that road | Keep their times |
| A token expires or is replaced | Refused with the old token | Keep their times: the grant still stands |

- **Somebody looks.** For the first two rows the plan of the act lists the app's running and waiting
  requests. A disabled app may have been a stolen one, so its requests are also listed for operators
  as "access ended" until somebody with the right above keeps or ends them. The act itself needs no
  right to command, and offers to end the requests only to a person who holds that right.
- **The one exception.** A request ends after its grant only where the grant was cut after the request
  was accepted.
- **A person who sent requests for occupants** and loses their own access is treated like the app of the
  first row: the requests keep their times and are listed.
- **A tenancy that ends** ends no request either. Its plan lists the requests in that space which start
  later, for the same choice.

**Staff who submit for an occupant** do so as themselves: the request records the person in place of an
app. Over the site link submitting, cancelling and ending are ordinary writes, under "Writes through
the site link". Ending is not let through while that setting is off: the owner's rule for the link lets
a stop switch through and no other change to equipment, a release included.

## Restarts, clocks and a lost link

- **Where it lives.** A request is a ledger record in `kelva-points`, beside the claims, with the id
  prefix `oq_`. A second table joins requests to points. The rule that a claim ends at the latest end
  lives there too, so the core ends the air on time with no service running. The request service is
  part of `kelva-schedules`, which already resolves targets through `kelva-model` and evaluates the
  base schedule. It checks the limits, starts bookings and reports status, for both kinds of request
  type. `kelva-api` calls it, and `kelva-node` declares it as a supervised child
  ([supervision-recovery.md](supervision-recovery.md)). It holds no state of its own.
- **One transaction.** A request's change, each claim it places or moves at that moment and the audit
  record commit together, before any device traffic for them. An air handler's claim, placed later in
  the start, has its own such transaction. If storage fails, new requests are refused, while ends
  and cancels go ahead from memory.
- **Which clock.** A running request ends on the boot clock, by its claim's deadline. The wall-clock
  end is stored only if the clock was trusted, and decides only after a reboot, as for any claim.
- **The node process restarts,** a planned restart and an update included. The claims are kept and
  checked at start, and the requests behind a kept claim are kept with it. The service places no claim
  for a request that had already started. One still `starting` whose write never landed is dropped on
  that point like any other failed start.
- **A planned shutdown** releases the claims and ends the running requests with `node_shutdown`.
  Waiting ones hold no claim and are kept.
- **The machine reboots.** The node waits for a trusted clock, 2 minutes at most by default. With
  one, claims and requests not yet at their end go on. Without one, the claims are released and their
  requests end with "clock not trusted". They stay ended when the clock returns; the app asks again.
- **A booking whose start passed while the node was down** has never run, so it is not a revival. It
  starts late if at least 30 minutes are left, and says so. Otherwise it ends as "missed".
- **The clock is not trusted while the node runs.** Bookings do not start and requests with a wall
  time are refused with `request_clock_untrusted`. A request for a length from now, such as 2 hours,
  is still accepted, and it does not outlive that boot. When trust returns, a booking whose start
  passed meanwhile is treated as after an outage: late with 30 minutes left, otherwise `missed`.
- **A controller restarts and clears its slot.** The node does not write the claim again. Demand,
  sequences and schedules are written again because they are standing writers; a request is one act,
  so its claim is reported lost like a person's. The request ends on that point with
  `lost_at_device`, and the app hears at once and may ask again. This is intended.
- **The request service dies, or is parked.** Claims it placed run to their ends, which are never
  open. New requests and cancels fail with an error until it is back; an operator can still release
  the point. A booking whose start passes is late or missed, as after an outage.
- **The link drops.** What the node accepted keeps its times. What it did not receive does not exist,
  and nothing queues it. The app sends the same call again with the same key and gets the first
  answer; a repeat never moves an end.
- **One key per call.** A submit without an `Idempotency-Key` is refused with the API's
  `invalid_idempotency_key`, because a blind retry would book, and later bill, the same air twice. A
  call of several dates has one key. The node keeps the
  call with the outcome of each date, refusals included, as long as its requests, so a repeat returns
  all of them and books nothing.

### A restore, a rollback or a return

Each puts an older store in place of the running one ([node-updater.md](node-updater.md)). That store
does not know which requests were cancelled since, nor which were accepted since. Left alone, a
cancelled Saturday would run and be billed, and a booked one would never come on.

- **Every open request in that store ends.** The node's first start on it ends every request that is not
  already ended, waiting ones included, with `restored`. It does so in one transaction, before the API
  serves and before anybody can reset Stop automation. A return keeps some claims; the Request claims
  among them are released with their requests.
- **A request the store never heard of is answered as lost.** The node records the span between the
  store's last commit and the swap, and keeps every span it knows. An id carries the time it was made
  (it is a ULID), so a status read or a cancel for an unknown id made in a span gets
  `request_lost_in_restore` with the span, to any caller, and says nothing about the request. So does an
  id made in a span that exists and is not the caller's to read. A later
  restore of a still older store loses the earlier span's record, but its own span covers that one.
- **The app asks again.** It hears of the ended requests by event and finds the lost ones by reading
  what it holds. A new call needs a new key for a request that ended `restored`; the key of a lost
  request is free again.
- The occupant references a restored store holds past 13 months are not shown, and are blanked as soon as
  the clock can be trusted for it ([occupant-services.md](occupant-services.md), "Blanking waits for a
  clock that can be trusted").

## What a request keeps

| Field | Rule |
| --- | --- |
| Id | One per request, never reused. Requests sent in one call name the first one accepted in it, which is how the dates of a repeat are linked |
| Type, and the app or the person who sent it | Set at the submit |
| Tenant | Empty from an app: the use record takes the tenant that holds the space. Staff may name one, under the rule for a one-off change |
| Start and end asked for | Instants, never changed afterwards, whatever ends the claim |
| Planned start | The start asked for less the type's early start: when the node means to begin |
| Actual start | The instant the request's first claim was placed, so an early start is included. It is written when the request leaves `starting` for any status but `ended`, which takes one whole path confirmed in place, and stays empty otherwise. So a request that was cancelled while waiting or `starting`, was `missed` or `could_not_start` has none and makes no use record. One that is `held_back` from the first moment has one, because it is in place |
| Actual end | The instant the request ended, with any cause |
| Spaces reached | Written at the start, from the accepted list. Two suites on one air handler stay two requests |
| Status and cause | From the closed lists below |
| Occupant reference | 1 to 64 ASCII letters, digits and `- _ . :`. Anything else is refused, so it has no room for a name or an email address |

**The occupant reference** goes back to the app that sent it and to a person who may end requests, on
the request itself. Nobody else reads it. An agent reads a request where its grant holds Read on the
space, always without the reference and the tenant ([site-model.md](site-model.md), "Tenants"). A
person reads the tenant with the right Read tenant records. The reference is never in an event, a
webhook, a log, a use record or the audit trail.

After 13 months the row stays with its id, type, sender, tenant, spaces, times, status and cause; the
occupant reference is blanked, and that is audited. The after-hours use records link to the row and
stay readable. A bundle made before the blanking still holds the reference until the bundle is
deleted, and the privacy text says so.

## Statuses and causes of an end

| Status | Meaning |
| --- | --- |
| `waiting` | Accepted, before its start |
| `starting` | Claims placed, not all confirmed, inside the start limit |
| `running` | In control on every point |
| `partly` | At least one whole path in control, with another point dropped or held by somebody else |
| `held_back` | In place, but no whole path in control: a stronger level, another writer in a stronger slot, or an outside value on a virtual array has it. The app is told the kind (a person, demand, an agent, outside), never who |
| `ended` | Over, with one cause |

Where two fit, the order is `ended`, `starting`, `held_back`, `partly`, `running`. The read also lists
each space with what became of it, so the one word hides nothing.

Every end that command authority defines for a Request claim has one cause here:

| Cause | When |
| --- | --- |
| `reached_end` | The end asked for, also when a confirmed loss of time brought the deadline closer |
| `cancelled` | The app that sent it, or for a request staff sent, a person |
| `superseded` | An adjustment only: a later adjustment on the same point took its place, or an opposite one turned it off. The app is told no more than that, also when both were its own; staff see which request did it |
| `value_moved` | An adjustment only: the value beneath moved, such as at a schedule boundary, and what the adjustment wrote is now outside its bound. The point returns to the value beneath |
| `ended_by_staff` | A person ends the request, or releases or takes over the Request claim |
| `stop_automation` | Stop automation is tripped, by a person or a restricted start, or is tripped when a booking starts |
| `could_not_start` | A check refused at the start, a write failed, a point was not confirmed inside the start limit, or a restart found that the write never landed. Carries the code |
| `missed` | The start passed while the node or the service was down and less than 30 minutes are left |
| `no_longer_offered` | A publish or an act takes the space, the type or a point away: a type or space withdrawn, a list that lost the point, a point off the allow list or disabled, its qualification voided by a new binding, a write model that no longer matches, a change to Hold, Safe value or no relinquish default, a replaced device |
| `other_writer` | Another writer's value is found in the Request slot |
| `lost_at_device` | The Request slot is found empty after a restart of the controller or a release by somebody else |
| `clock_untrusted` | A reboot with no trusted clock |
| `node_shutdown` | A planned shutdown |
| `restored` | A restore, a rollback or a return |

A stronger claim, a device that stops answering after the start, an edit of the level table and an app
that lost its access end nothing. A request on a device that went silent keeps its place, and the
status names the point as not confirmed. A test holds this table to the ends in command authority, so a
new one cannot be added there without a cause here.

**When a publish changes a list,** a running request keeps the list it started with, less what the
publish takes away. Points that joined are not commanded, and an air handler newly marked "follows its
zones" leaves the path instead of breaking it.

A waiting request takes the accepted list at its start. A publish that withdraws its type or its space,
or puts a point on the list that cannot be offered, ends it there and then, so the app hears early. A
list that only waits to be accepted again takes no new requests but ends no booking: a replaced unit
should not cost a month of them. A booking whose start comes before the acceptance ends then with
`no_longer_offered`. The plan of the publish names the requests it ends and the first booking that
needs the list accepted, and a person with the right may accept it in the same publish.

The status read, the events of [occupant-services.md](occupant-services.md) and the after-hours use records of
[schedules-calendars.md](schedules-calendars.md) all read these lists, so they cannot disagree.

Every accept, refusal, cancel, start and end is an audit record. It names the sender and the request id.
A refused request has no row and no id, so its record names the sender, the type, the space, the times
asked for and the code; refusals for rate are one record a minute per app, with a count.
The occupant reference stays on the request row, where it is blanked after 13 months, and is not
copied into the audit trail, which is kept for the node's life (owner, 2026-12-21, AIO-270).

## Not in the first version

- Temperature, fan-only or lighting requests after hours.
- Staff approval before a request is accepted.
- Minimum charges and rates, which are commercial and not in the node.
- Repeats held by the node.

## Owner questions

| # | Question | Recommendation | Answer |
| --- | --- | --- | --- |
| 1 | May a tenant book ahead, and does the node keep repeats? | Up to 30 days ahead; one request per date | Yes, as recommended (owner, 2026-12-21) |
| 2 | How long may after-hours air be kept on? | 12 hours per request, 24 hours unbroken per space, both site settings | Yes, as recommended (owner, 2026-12-21) |
| 3 | Is the occupant reference kept out of the permanent audit trail? | Yes, on the request only | Yes, as recommended (owner, 2026-12-21) |
| 4 | Does booked air keep running when its app's access is cut? | Yes, listed for staff to end | Yes, as recommended (owner, 2026-12-21) |

## Tests

**Combining and limits**

- Two tenants on one air handler: the later request ends earlier; the first is cancelled; both end.
- Two apps taking turns in one space reach the limit; a neighbour on the same air handler does not. A
  gap of 59 minutes and one of 60; a gap filled by the base schedule; one filled by a one-off change.
- Early start against each limit: 12 hours asked with 60 minutes early is refused, 11 is accepted.
- Exactly 30 days ahead and one second more; each cap and the rate at its value and one above it.
- 31 dates in one call with one bad date: 30 accepted, one refused, and the same call again returns the
  same 31 answers. A submit with no key.
- An end in the past, an end after the grant, 29 and 30 minutes left on a late arrival.
- A request across both clock changes; a request that overlaps the morning schedule.
- A "too warm" during after-hours air ends with it.

**Starting and dropping**

- One point of the list fails its check: nothing is written on any point.
- The zone write fails; the zone's device never answers; another writer's value is in the Request slot
  of the zone, then of the air handler: the fan is never written, and the cause and code are right.
- The air handler write fails after the zone is confirmed: the zone is released.
- Two of three zone units confirm; one drops later; the last one drops.
- Each layout of the table, with a drop on each of its points.
- A zone write that lands after the start limit is taken back by the second look.
- A point on Hold, one with no relinquish default and one with write model "none": not offered. Each
  change of the `no_longer_offered` row, with one request waiting and one running.
- A list that shares a point with an adjustment type is refused at save and at publish.
- A list accepted or a type published without Administer access, and by an agent: refused.

**Ending**

- Every end that command authority defines gives exactly one cause, checked against its list.
- Stop automation with one running, one waiting past the reset and one whose start falls while it is
  tripped: the reset revives nothing and only the later one starts.
- An operator override over a running request that ends before it, and one that ends after it.
- An outside value on a virtual array; another writer in a stronger slot: `held_back`, then in control.
- A controller restart that clears the slot: nothing is written again and the app hears.
- App B cancelling app A's request, and an id that does not exist: the same answer; each row of the access table, with one request waiting and one
  running; a Security administrator who disables an app is offered no way to end its requests.
- An agent whose grant names the request type, and a token marked as an agent's: submit, cancel and
  end are each refused, with Stop agents tripped and not.

**Restarts and restores**

- A process restart, one while `starting`, a planned shutdown, a reboot with a trusted clock and one
  without, and a booking whose start fell in the outage with 29 and with 30 minutes left.
- For a restore, a rollback and a return: a request cancelled after the older store was made does not
  run; one accepted after it is answered as lost; none starts after Stop automation is reset; a crash
  in the middle of that first start leaves the same result.
- The request service panics, stalls and is parked while a request runs: the air ends on time.
- Storage fails while a request runs: a new one is refused, and a cancel and an end go ahead.
- The clock loses trust with one request waiting and one running; a length from now is accepted.
- The same call with the same key after the link drops; the same key with another end.

**Records and privacy**

- No actual start for a request cancelled while waiting, one that was missed, one whose zone claim was
  placed and never confirmed, and one cancelled while `starting`. With an early start the actual start
  lies before the start asked for. One held back by an override from its first moment has one.
- One ended early keeps the end asked for.
- A unit is replaced with bookings waiting: they stay, no new one is taken, and one whose start comes
  before the new list is accepted ends with `no_longer_offered`.
- A request older than 13 months: the reference is blank and its use record still opens it.
- An occupant reference with a space, a control character or 65 characters is refused. None appears in
  an event, a webhook, a log line, a use record or an audit record, nor in an agent's read.

## Sources

Read on 2026-12-21. A vendor's published scenarios for overtime air describe bookings ahead, starting
early for comfort, repeats and shared equipment. Published lease clauses show two-hour minimums, notice
the working day before, and charges per zone, floor or air-handling unit. The Modelica Buildings
Library's documentation of its Guideline 36 classes describes a zone group as occupied by its schedule
or by a local override, and an air handler as occupied when any of its zone groups is. No text of a
standard is reproduced.

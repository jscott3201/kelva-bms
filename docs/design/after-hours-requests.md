# Design note: after-hours requests

Status: the owner answered all three owner questions on 2026-12-21, each as recommended. Design
only: nothing here is built or measured, and every number is a starting value. Issue AIO-159,
milestone v0.8 Operate. It settles the points that [api-agent-interface.md](api-agent-interface.md),
"Two kinds of request type", listed as open. What is not marked as the owner's is the design lead's
call.

## Summary

An occupant asks a tenant app for air outside working hours. The app submits one request to the
node, with a space, a start and an end. The node checks everything the request would command, keeps
the request, and holds the space and the air handler that serves it occupied until the latest end
anyone asked for.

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

1. Each space the type covers gets the occupied points of the terminal units that feed it.
2. Each gets the occupied point of the air handler upstream of those units, by the `feeds` relation
   with medium air. Where the air handler already follows its zones, through its controller or a
   sequence, a person marks it "follows its zones" and it is not commanded.
3. A person accepts the resolved list. A space whose air handler has neither an accepted point nor
   that mark is not offered, and the publish report says so.

Nothing further upstream is commanded. Chillers, boilers and pumps answer the air handler's call
through their own controls, as on a working day. Other tenants' zones on the same air handler are
not opened: a request opens the asked space only.

**The two kinds stay apart.** A type's resolved list may hold no point that an adjustment type also
commands. The lists are compared when a type is saved and at every publish.

**Only points that let go.** A space is not offered if any point on its list has a behaviour on loss
of Hold or Safe value. On such a point the air would go on after a stop or a loss with no request
behind it and no end. The publish report names the point. Changing a point to Hold or Safe value
later lists the types that stop being offered there, and ends their running requests first.

**All or nothing at the start.** Every point on the list passes the full check of command authority
(allow list, test write, right, level, stop switches) before the first claim is placed. If one
fails, the request is refused, or ends with "could not start" if it was booked, and nothing is
written. A tenant is never told yes for a zone with no fan behind it.

**After the start, parts can drop.** A request ends on a point when the claim there ends early. It
goes on for the rest, with status `partly`, while it still has the air handler and one zone unit.
Below that it ends everywhere, because air that cannot arrive should not be reported as running.

## Start, end and repeats

- **Start.** Now, or up to 30 days ahead (owner, 2026-12-21). A booked request holds no claim until
  its start. At its start the node checks everything again, because the grant, the model or a stop
  switch may have changed.
- **Repeats.** The node keeps none. The app sends one request per date, up to 31 in one call, each
  accepted or refused on its own. A tenant who needs air every Saturday for a year needs a schedule
  change, which staff make.
- **Start early.** A type may start the air 0 to 120 minutes before the start asked for, default 0,
  so the space is comfortable on time. The request keeps both times, so the use record can show them.
- **Times are instants.** The app sends RFC 3339 instants, and the node keeps UTC. "Until 22:00" is
  turned into an instant by the app, in the site's time zone, which the list of request types
  returns. A clock change moves nothing.
- **Late arrival.** The node's clock decides. A request whose end has passed is refused. One whose
  start has passed but whose end has not starts now.
- **Working hours.** A request may overlap scheduled occupied time. It changes nothing then, and the
  use record counts only the time outside the schedule.

## Limits

The occupant reference is text the app chooses, so no limit rests on it alone.

| Limit | Default | Range | Refusal code |
| --- | --- | --- | --- |
| Length of one request | 12 hours | 30 minutes to 24 hours | `request.too_long`, `request.too_short` |
| Unbroken after-hours time in one space, over all requests from all apps; a gap under 60 minutes does not break it, scheduled occupied time does | 24 hours | 4 to 72 hours | `request.run_limit`, with the latest end that would be accepted |
| Booked ahead | 30 days | 0 to 90 days | `request.too_far_ahead` |
| Requests waiting or running per space | 40 | 1 to 100 | `request.space_full` |
| Requests waiting or running per app | 500 | 1 to 2,000 | `request.app_full` |
| New requests per space per hour | 40, so a month of bookings fits | 1 to 100 | `request.rate`, with the wait |

The limits are site settings in the Command and safety group; a request type may set a lower value,
never a higher one.

A request past a limit is refused whole and never shortened, so nobody is told 22:00 and gets 20:00.
Longer use is a one-off change to the schedule, made by staff, which may name the tenant.

The space limit is the one that stops two apps from holding the air on by taking turns. It counts
per space, not per air handler, so one busy tenant cannot use up a neighbour's hours.

Moving a claim's end later raises authority. It takes the durable commit and its audit record first,
stays inside the app's grant, and sends nothing to the device. A request may not end after the
grant it was sent under.

## Cancelling and ending

| Who | May end |
| --- | --- |
| The app that submitted it | Its own requests, inside its own spaces. Another app's request is refused for scope |
| An operator or above, with Invoke on operator actions | Any request, one at a time or all on a unit, with a reason. The app hears "ended by staff", never who |
| An agent, or a token marked as an agent's | None. Submit, cancel and end have the agent road `none`, for every request type and whatever the grant says, and no proposal either. So no Request claim ever stands behind an agent, and Stop agents has none to release |

- A claim at a stronger level (a person, demand response, an agent) only shadows the Request claim.
  The requests stay, their ends do not move, and they are in control again if the stronger claim ends
  first. So an operator who wants the air off for an hour overrides the point.
- The last cancel on a point releases the claim by the checked release: only if the slot still holds
  the node's value, then read back.

**When the app loses its access,** requests already accepted are treated by what was lost:

| Lost | New requests | Accepted requests |
| --- | --- | --- |
| The grant is revoked, or the app is disabled | Refused | Ended, waiting and running. The plan lists them before the administrator confirms |
| The setting "Occupant requests through the site link" is turned off, or a person takes the remote flag off the grant, one by one or for every outside party at once | Refused from that road | Keep their times. The plan lists them and offers to end them too |
| An access window closes by itself | Refused from that road | Keep their times |
| A token expires or is replaced | Refused with the old token | Keep their times: the grant still stands |

The claim belongs to the request service, so an app's session ending never ends a request. Staff who
submit for an occupant do so as themselves: over the site link that is an ordinary write, under
"Writes through the site link".

## Restarts, clocks and a lost link

- **Rows.** A request is a ledger record in `kelva-points`, beside the claims, with the id prefix
  `oq_`. A second table joins requests to points. The request service is a supervised child that
  reads them; it holds no state of its own.
- **One transaction.** A request's change, the new end of each claim it touches and the audit record
  commit together, before any device traffic. If storage fails, new requests are refused, while ends
  and cancels go ahead from memory.
- **Which clock.** A running request ends on the boot clock, by its claim's deadline. The wall-clock
  end is stored only if the clock was trusted, and decides only after a reboot, as for any claim.
- **The node process restarts.** The claims are kept and checked at start, and the requests behind a
  kept claim are kept with it. The service places no claim for a request that had already started.
- **The machine reboots.** The node waits for a trusted clock, 2 minutes at most by default. With
  one, claims and requests not yet at their end go on. Without one, the claims are released and their
  requests end with "clock not trusted". They stay ended when the clock returns; the app asks again.
- **A booking whose start passed while the node was down** has never run, so it is not a revival. It
  starts late if at least 30 minutes are left, and says so. Otherwise it ends as "missed".
- **The clock is not trusted while the node runs.** Bookings do not start and requests with a wall
  time are refused with `request.clock_untrusted`. A request for a length from now, such as 2 hours,
  is still accepted, and it does not outlive that boot.
- **A controller restarts and clears its slot.** The node does not write the claim again. Demand,
  sequences and schedules are written again because they are standing writers; a request is one act,
  so its claim is reported lost like a person's. The request ends on that point with
  `lost_at_device`, and the app hears at once and may ask again. This is intended.
- **The request service dies.** Claims it placed run to their ends, which are never open. Cancels
  fail with an error until it is back; an operator can still release the point.
- **The link drops.** What the node accepted keeps its times. What it did not receive does not exist,
  and nothing queues it. The app sends the same call again with the same `Idempotency-Key` and gets
  the first answer; a repeat never moves an end.

## What a request keeps

| Field | Rule |
| --- | --- |
| Id | One per request, never reused. Requests sent in one call share a batch id, which is how the dates of a repeat are linked |
| Type, app, and whether staff sent it on someone's behalf | Set at the submit |
| Start and end asked for | Instants, never changed afterwards, whatever ends the claim |
| Early start, actual start, actual end | Separate instants. The actual start is empty for a request that never ran, so one cancelled while waiting is told apart from one that ran |
| Spaces reached | Written at the start, from the resolved list. Two suites on one air handler stay two requests |
| Status and cause | From the closed lists below |
| Occupant reference | Untrusted text, capped and cleaned |

After 13 months the row stays with its id, type, app, spaces, times, status and cause; the occupant
reference is blanked, and that is audited. The after-hours use records link to the row and stay
readable.

## Statuses and causes of an end

| Status | Meaning |
| --- | --- |
| `waiting` | Accepted, before its start |
| `starting` | Claims placed, not yet confirmed at the equipment |
| `running` | In control on every point |
| `partly` | Running, with some points dropped |
| `held_back` | A stronger level is in control; the app is told the kind (a person, demand, an agent), never who |
| `ended` | Over, with one cause |

The causes are `reached_end`, `cancelled`, `ended_by_staff`, `stop_automation`, `source_lost`,
`node_shutdown`, `restored`, `other_writer`, `lost_at_device`, `clock_untrusted`, `could_not_start`,
`missed` and `grant_ended`. A refused request gets a code and an audit record, never a row. The status read, the
events of AIO-960 and the after-hours use records of
[schedules-calendars.md](schedules-calendars.md) all read this list, so they cannot disagree.

Every accept, refusal, cancel, start and end is an audit record. It names the app and the request id.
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

## Tests

- Two tenants on one air handler: the later request ends earlier; the first is cancelled; both end.
- One point of the list fails its check: nothing is written on any point.
- Two apps taking turns in one space reach the limit; a neighbour on the same air handler does not.
- Stop automation with one running and one waiting: the running one ends, the waiting one does not
  start while the switch is tripped, and the reset revives nothing.
- A process restart, a reboot with a trusted clock, a reboot without one, and a booking whose start
  fell in the outage.
- A repeat with the same key after the link drops; the same key with another end; an end in the past.
- A request across both clock changes; a request that overlaps the morning schedule.
- An agent whose grant names the request type, and a token marked as an agent's: submit, cancel and
  end are each refused, with Stop agents tripped and not.
- App B cancelling app A's request; and each row of the access table, with one request waiting and one
  running.
- A point on Hold: the space is not offered. A point changed to Hold while a request runs.
- An operator override over a running request that ends before it, and one that ends after it.
- A controller restart that clears the slot: nothing is written again and the app hears.
- A list that shares a point with an adjustment type is refused at save and at publish.
- A request cancelled while waiting has no actual start; one ended early keeps the end asked for.
- A request older than 13 months: the reference is blank and its use record still opens it.
- An occupant reference with control characters, and one past its length.

## Sources

Read on 2026-12-21. A vendor's published scenarios for overtime air describe bookings ahead, starting
early for comfort, repeats and shared equipment. Published lease clauses show two-hour minimums, notice
the working day before, and charges per zone, floor or air-handling unit. The Modelica Buildings
Library's documentation of its Guideline 36 classes describes a zone group as occupied by its schedule
or by a local override, and an air handler as occupied when any of its zone groups is. No text of a
standard is reproduced.

# Kelva design note: alarms and events (AIO-10)

Exported on 2026-12-19 from the accepted note. This file is now the source: amend it by pull request. Diagrams were not exported; a line in italics marks where each one stands in the original.

Status: accepted by the owner on 2026-12-19 as the baseline for the alarm service, with all eight owner decisions answered as recommended. Design only; nothing is built or measured. Thresholds and defaults in it remain proposals for a site to edit. The workflows people run with alarms (lifecycle, suppression causes, ownership, handover, metrics, work items) are in the later [alarm handling](alarm-handling.md) note, which wins where the two differ. Amended on 2026-12-19 with the corrections of the cross-feature reviews; the section “Amendments after the cross-feature reviews” lists each change and its source.

## Summary

The alarm service in `kelva-alarms` keeps one alarm record per source and condition, and writes what happens to them to the node’s one append-only journal, which lives in the bottom crate, `kelva-base` (AIO-79). An alarm is something a person must act on within a day. Anything slower is a fault case or a report, not an alarm.

- **Three ways in, one record.** The node evaluates point alarms from a closed set of five algorithms. It mirrors alarms that BACnet controllers already report. Other services post conditions they own: node health, active sequences and fault cases.
- **Four priorities:** Critical, High, Medium, Low. They line up with the library’s fault severity 1 to 4 and with Guideline 36 alarm levels.
- **Quiet by design.** Delays, deadbands, an enable condition, hold on bad data, device-offline roll-up, shelving with an end time, and a monthly report of the worst offenders.
- **Routing is a class.** A class says who is told, what needs acknowledgement and how it escalates. Delivery is in the workspace, by email and by signed webhook, each through its own durable queue.
- **One list.** The operator sees alarms and open fault cases in one attention list. They stay two kinds of record.
- **Alarms never command equipment.** A reaction to an alarm is a sequence, deployed and promoted like any other.
- **Works with AI off.** Agents may read, note and propose. They do not acknowledge, shelve or change routes.

## Scope and what is already settled

This note covers feature set FS-12: limit and state alarms, classes and routing, escalation, acknowledgement with notes, shelving and suppression, notification by email and webhook, and guided response steps. It also sets what the alarm service writes to the node’s one event journal (AIO-79), which the alarm list, the audit view and the event stream all read.

Out of scope: fault rules and the life of a fault case (AIO-16), the write path (AIO-15), trends (AIO-55), calendars (AIO-56), the wire format of the API (AIO-18). Fire and life safety annunciation is out of scope for the product; the node is not a life safety panel and must not be relied on as one.

The design rests on these accepted decisions.

| Settled elsewhere | What it means here |
| --- | --- |
| Every single-site service is open (AIO-11) | The whole alarm service is open core. |
| The node supervises existing controllers and coexists with a building management system (BMS) that is already there (AIO-8, AIO-19) | Controllers keep their own alarms. The node reads them and adds its own. |
| No configuration writes to field devices (AIO-8) | The node does not edit a controller’s alarm setup. Its own entry in a recipient list is the one exception, added or removed by the alarm recipient entry device action from v0.7 Diagnose ([remote-administration.md](remote-administration.md)). |
| Samples carry a quality: ok, stale, bad (with its cause), down, disabled, never read; flags are kept apart from quality (AIO-8) | An alarm is never raised or cleared from a bad sample. |
| Points and equipment have stable ids; relations such as feeds are accepted facts (AIO-9) | Alarm rules key on ids. Suppression follows accepted relations only. |
| Nothing writes to equipment except through command authority (AIO-15) | Alarms have no outputs. Acknowledging on a device is a device action that only command authority sends. |
| Shadow deployments never act (AIO-31) | A shadow sequence’s alarm outputs go to its divergence report, never to the operator. |
| Light work items and webhooks, no work orders (FS-17) | An alarm can open a work item and call a webhook. It does not manage the job. |
| Design audit for 21 CFR Part 11, no claim now | The journal is append-only and hash-chained; acknowledgement names a person. |
| The node works with AI off | No alarm behaviour depends on an agent. |

## The alarm model

Four terms carry the design, and each means one thing.

| Term | Meaning |
| --- | --- |
| Event | An immutable journal entry: something happened, at a time, to a subject, by an actor. |
| Condition | Something that can be true or false about a subject: a point, a unit of equipment, a device, a deployment or the node. |
| Alarm | The standing record of one condition at one subject. It exists once, however often the condition comes and goes. |
| Occurrence | One pass of an alarm from active back to normal. Acknowledgement and notes attach to an occurrence. |

### State

An alarm holds three independent facts. Keeping them apart is what lets a shelved alarm keep recording and an offline device keep its last known state.

| Fact | Values |
| --- | --- |
| Condition | normal, active (with a detail such as high, low, state, command failure), unknown |
| Acknowledgement of the open or last occurrence | not required, unacknowledged, acknowledged (who, when, note) |
| Presentation | shown, shelved (until a time), suppressed (by a named cause), out of service (by a person, with a review date) |

`unknown` is the state while the input is not trustworthy: the sample is stale, the device is down, the device reports the point faulty, or nothing was read since boot. An alarm binding may let the device’s fault flag pass, with a reason and an approver, for an alarm whose job is to watch that sensor. Entering or leaving `unknown` is not an occurrence and notifies no one. This maps to the BACnet event state FAULT, which the standard also keeps apart from OFFNORMAL.

The list an operator works is: active and unacknowledged, then active and acknowledged, then cleared but still unacknowledged where the class requires it. Shelved, suppressed and out of service alarms sit in their own views with a count that is always visible. Nothing is ever hidden without a count.

### Priority

Priority says how soon a person must act. It is set on the rule, not on the class, and there are four.

| Priority | Act within | Typical case | Library severity | Guideline 36 level |
| --- | --- | --- | --- | --- |
| Critical | 10 minutes | Freeze risk, loss of a critical space, plant trip | 1 critical | 2 critical equipment |
| High | 1 hour | Unit down with occupants affected | 2 high | 3 urgent |
| Medium | The shift | Degraded but serving | 3 warning | 4 normal |
| Low | The next working day | Needs attention, nobody is affected yet | 4 info | 4 normal |

Guideline 36 level 1 is life safety, which the node does not annunciate. The response times are proposals for a site to edit. A condition nobody needs to act on within a day is not an alarm: it is journaled as an event, or it is a fault case.

A mirrored BACnet alarm arrives with a priority of 0 to 255. A per-site table maps bands to the four priorities. The proposed default, still to be checked against the standard: 0 to 63 Critical, 64 to 127 High, 128 to 191 Medium, 192 to 255 Low.

### Class

A class is the routing and acknowledgement policy many alarms share. It plays the part of an alarm class in a BMS or a BACnet Notification Class. It holds:

- which transitions need acknowledgement (to active, back to normal), and whether a note is required;
- the route: who is told first, and the escalation steps after it;
- quiet hours, by a schedule or calendar from the schedules service;
- the text and link shown as the response steps, where the rule has none of its own.

The node ships a small starting set a site can edit: Equipment, Comfort, Energy, Communications and Node. A rule names one class. Priority and class stay separate so that a Critical comfort alarm and a Critical node alarm can go to different people.

## Where alarms come from

There are three ways a condition reaches the service. All three end in the same alarm record, so classes, acknowledgement, shelving and routing work the same for each.

| Intake | Who decides the condition | Examples |
| --- | --- | --- |
| Evaluated | The alarm service, from the sample stream | Space temperature high, pump status off while commanded on |
| Mirrored | A field controller; the node reads its event state | A VAV controller’s intrinsic low airflow alarm |
| Posted | Another node service, which raises and clears it | Device offline, sequence holding, a fault case that needs someone today |

### Evaluated alarms: a closed set of algorithms

The service evaluates point alarms itself, with five algorithms and no more. Each is a small pure state machine with a full test table. They follow the BACnet event algorithms of the same purpose, so a rule can later be served as a BACnet event without translation.

| Algorithm | Raises when | Settings |
| --- | --- | --- |
| Out of range | An analog value is above the high limit or below the low limit | high, low, deadband |
| Deviation | An analog value is further from a setpoint point than allowed | above, below, deadband, the setpoint point |
| State | A binary or multistate value is one of the named alarm states | the alarm states |
| Command mismatch | Feedback differs from the commanded value | the feedback point, tolerance |
| No data | A point has had no good sample for longer than allowed | the time allowed |

Every rule also carries:

- an **on delay** and an **off delay**, counted on the monotonic clock;
- an optional **enable condition**: a point and a value, with a settle time after it turns true. A low airflow alarm is evaluated only while the fan is proven on. This is BACnet’s Event\_Algorithm\_Inhibit\_Ref by another name;
- a priority, a class, and the response text or playbook link.

Anything beyond these five is not a bigger alarm rule. It is a fault rule or a sequence, written in CDL, verified in the library and run by the engine. The sequence deployment note made the same choice for event actions: no second rule engine on the node.

Rules are evaluated on each new sample of the points that have rules, plus a timer for delays. Evaluation reads the sample after unit conversion at the binding, so limits are stored in the point’s unit; the workspace shows them in the display unit.

### Rules come from templates

An equipment template in the site model can carry alarm rules with default limits. Applying the template proposes the rules for that unit; a person accepts them, singly or in bulk. This is the same proposed and accepted pattern the site model uses for classes and relations. A site can also write a rule on any enabled point by hand.

### Mirrored alarms

Controllers at an existing site already alarm, and usually report to the BMS. The node shows those alarms without touching the controller’s setup. The BACnet section below gives the mechanics.

Haystack and Modbus carry no alarm state. Points read over them get evaluated alarms only.

### Posted conditions

A service that owns a condition posts it with a stable key, and clears it itself. The alarm service never decides these, and never clears them on a timer.

| Owner | Conditions it posts |
| --- | --- |
| Drivers | Network down, device offline, device replaced, changed, back or followed at another address and awaiting a person’s confirmation, duplicate device instance, BMS override state unreadable for two BMS read periods (AIO-19, AIO-147) |
| Command authority | Claim failed or refused on an active deployment, claim parked after repeated refusals, orphan priority slot found at boot, lease lapsed, either stop switch engaged |
| Runtime host | Active sequence holding, instance parked with its reason (a second panic, a frame that the engine's clock has no place for, an engine that cannot be made or whose making hung), instances shed under overload, fresh start after a long gap. None for an agent run, one that an agent started and nobody has taken over, made live or promoted: its report says it ([agent-tools.md](agent-tools.md), “Shadow runs of its own drafts”) |
| Active sequences | Alarm outputs the program declares, with the level it declares |
| Fault service | A case whose policy says a person must act within a day |
| Node | Disk filling, history recording stopped for want of disk, clock jump, node clock not trusted (the one clock trust gate, AIO-83), a virtual machine without the clock profile (High, AIO-405), a memory limit that is set and not in force, resident memory over the `MemoryHigh` figure (both Medium, AIO-263), node store damaged and journal chain broken (both High, AIO-448, AIO-1117), the head site revision damaged (High) or an older one (Medium, AIO-1270), the node store not checked whole for more than 7 days (Medium, AIO-1304), ended access not yet carried over into an older store, so remote access is closed and, where the alarm says so, automation is stopped (High, AIO-1092), nobody left who can administer after going back (High, AIO-1065), configuration drift found by the configuration service (Low by default, AIO-90), backup failed, certificate near expiry, notification destination failing |

What a start of the node found out about overrides (lost, not confirmed, sent, or brought into control) is an event of command authority and no condition, since nothing clears it ([command-authority.md](command-authority.md), “What a start does with each claim”; from v0.6, AIO-1284).

Only active deployments post sequence alarms. A shadow instance’s alarm outputs are recorded in its divergence report.

## BACnet: intrinsic reporting and event enrollment

A BACnet controller alarms in two ways. With intrinsic reporting the object itself holds the limits and the event state. With an Event Enrollment object a separate object watches another object’s property. Both report through a Notification Class, which holds the priority per transition, which transitions need acknowledgement, and the list of recipients. To the node both look the same from outside: an object with an event state, acknowledged transitions and timestamps.

### How it maps

| BACnet | Kelva |
| --- | --- |
| Object with Event\_State other than NORMAL | A mirrored alarm on the point bound to that object, or on the device where no point is bound |
| OFFNORMAL, HIGH\_LIMIT, LOW\_LIMIT | Condition active, with the detail kept |
| FAULT | Condition unknown; the point’s reliability is shown |
| Event type (out of range, change of state, command failure, floating limit) | The matching algorithm name, for display and filtering |
| Notification Class priority for the transition | Priority, through the per-site band table |
| Ack\_Required and Acked\_Transitions | Acknowledgement required, and whether it was given at the device |
| Event timestamps | Source time on the occurrence; the node’s own time is kept beside it |
| Message text | Shown as untrusted field text: length capped, escaped, never interpreted |
| Notify\_Type EVENT rather than ALARM | Journaled as an event; no alarm |

### Reading: poll is the base, notifications are a hint

The node asks each BACnet device for its event information on a slow cycle, proposed at 60 seconds, paced with the rest of that device’s requests. A device that does not support the service falls back to the alarm summary, then to reading event state on the enabled points. The poll is the truth, because it is complete after any outage and needs nothing changed on the controller.

A controller sends notifications only to recipients in its Notification Class. Adding the node there is a configuration write to the controller, which the driver binding note allows only as a device action. So a person adds the node as a recipient where they want faster alarms. From v0.7 Diagnose that is the alarm recipient entry device action, a guided act per device in the toolbox's engineering mode that changes only the node's own entry ([remote-administration.md](remote-administration.md), item 7), off by default and refused at a site with a BMS unless enabled for that device; before then, and for any controller the act cannot reach, the person uses the controller's own tool (owner, 2026-12-21, [device-onboarding.md](device-onboarding.md), question 2). When a notification arrives the node uses it to poll that device at once and to keep the message text. It never raises or clears an alarm from a notification alone: an unconfirmed notification can be lost, and the confirmed kind only proves receipt.

No double alarms: where a point has a mirrored alarm and the site also writes an evaluated rule on the same point, both exist and the list groups them under the point. The site can turn mirroring off per device.

### Acknowledging

An acknowledgement made at the device, from the BMS or a controller display, shows on the node at the next poll as acknowledged at the device. The node cannot always know who did it and says so.

An acknowledgement made on the node is local by default. A per-network setting lets the node also send AcknowledgeAlarm to the controller. It is off by default because at a site with a BMS the BMS is the console of record, and a second console clearing its unacknowledged alarms would surprise its operators. When it is on, the request is a device action: one kind of entry in the command ledger, sent through the driver’s write half, which only command authority holds, with its own right, and journaled with the person’s name (AIO-15). At a site with a BMS it is also off for each device until it is enabled for that device. A failed device acknowledgement leaves the node’s own acknowledgement in place and shows the failure.

### Serving alarms over BACnet

The first release serves a minimal device only, so the node does not serve its own alarms as BACnet event objects. The five algorithms and the class are shaped so this can be added with the point mirror later.

### What the stack offers today

Read in `rusty-bacnet` at commit `f7b6df9`: the client reads event information in pages, the alarm summary and the enrollment summary; it receives confirmed and unconfirmed event notifications on a bounded channel of 64 by default; and it sends a caller-built AcknowledgeAlarm. The operations layer the node uses wraps the three reads. It does not yet wrap the notification stream or acknowledgement. Those are asks below.

## Alarms and fault cases in one list

The operator works one attention list that holds alarms and open fault cases, and the two stay different records underneath. They differ in what matters to the person reading them.

|  | Alarm | Fault case |
| --- | --- | --- |
| Says | Something is wrong now | Something is degraded, and here is the likely cause |
| Time to act | Minutes to a day | Days to weeks |
| Ends when | The condition returns to normal | A person closes it after a fix and a re-test |
| A person’s first step | Acknowledge | Assign or accept |
| Carries | Value, limit, response steps | Evidence, playbook, energy impact, fix, receipt |
| Owned by | Alarm service | Fault service (AIO-16) |

Making every fault an alarm would fill the list with slow problems and bury the urgent ones. Keeping two lists would make the operator check both. So the list is one view over two kinds, built in the API from both services.

### The proposed boundary with the fault service

The fault detection note (AIO-16), which owns cases, agreed these seven points on 2026-12-19, with the refinements folded in below. The owner accepted both notes on 2026-12-19.

1. A fault rule’s Boolean output never becomes an alarm directly. The fault service turns verdicts into a case; one case is one row in the list, however many times the rule fires.
2. A case appears in the attention list with the priority the fault service gives it. The library’s card severity, 1 critical to 4 info, maps one to one onto the four priorities as the starting value.
3. Where a case needs someone today, the fault service posts a condition to the alarm service, keyed by the case. That gives the case the alarm machinery it needs and no more: routing, escalation, notification and acknowledgement. Of the 137 library rules today, none is severity 1, 29 are severity 2, 106 are severity 3 and 2 are severity 4, so most cases would not post. Which cases post is a site setting on the fault side, with severity 1 and 2 as the default.
4. Acknowledging that alarm means seen. It does not assign, accept or close the case. Closing, snoozing or dismissing the case clears the alarm, and reopening the case posts it again. A case in re-test holds no active alarm. A case whose rule is not being evaluated stays open and marked, and its alarm does not clear.
5. A case and its posted alarm show as one row, the case, carrying the acknowledgement state.
6. An active alarm can be attached to a case as evidence, by a person only in the first release; nothing is attached by inference. Attached alarms fold under the case row and stop notifying on their own while the case is open, unless they are Critical. They notify again if still active when the case closes, is dismissed or is snoozed.
7. The two crates do not depend on each other. The fault service declares the small interface it needs to post a condition; the node binary wires it to the alarm service. Case events reach the journal through the same wiring.

Suppression between fault rules, the card’s `suppresses` and `suppressed_by` fields, and fault clusters stay with the fault service.

## Acknowledgement, shelving and keeping the list quiet

### Acknowledgement

Acknowledging says a named person has seen this occurrence and owns the response. It changes nothing in the building.

- It applies to one occurrence. If the alarm returns and comes back, the new occurrence is unacknowledged.
- It records who, when, from where and an optional note. A class can require the note.
- A class says which transitions need it. The proposed defaults: Critical and High need acknowledgement and stay in the list after they clear until acknowledged; Medium needs it while active; Low needs none and leaves the list when it clears.
- Bulk acknowledgement works on a filtered selection of up to 50 and never includes Critical alarms, which are acknowledged one at a time.
- Notes can be added by anyone with read access to the alarm, at any time. A note is never edited or deleted; a correction is a new note.

### Shelving and out of service

Shelving is a person saying: I know, stop telling me for a while.

- It needs a reason and an end time. Proposed default 8 hours, ceiling 7 days, the same ceiling as an operator override.
- A shelved alarm keeps evaluating and keeps journaling. It sends no notifications and moves to the shelved view.
- When the shelf ends and the condition is still active, the alarm returns to the list as unacknowledged and notifies again.
- Shelving a Critical alarm needs a separate right.

Out of service is for an alarm that should not run for now: a sensor awaiting replacement, a unit under construction. It needs its own right, a reason and a review date, and it shows in a standing list with its age.

### Suppression by design

Suppression is automatic and always has a named cause that shows on the alarm.

| Cause | Effect |
| --- | --- |
| Enable condition false, or inside its settle time | The rule is not evaluated; the alarm is normal with the cause shown |
| Sample not good, or the device reports the point faulty | The condition holds its last state, marked unknown; no transition |
| Device or network offline | One alarm on the device. Its points’ alarms go unknown and are counted under it |
| A named upstream condition | A rule may name one condition on the same unit or on equipment that feeds it. While that is active, this alarm is suppressed |
| Unit marked under maintenance | A person sets it on the equipment with an end time; its Medium and Low alarms are suppressed |

The upstream cause is the Guideline 36 idea of suppressing load alarms when their source has failed, limited to one hop along an accepted `feeds` relation in the first release. Critical alarms are suppressed only by the first three causes.

### Nuisance control

The aim is a list where every row deserves a person’s attention. The measures, in the order they act:

1. **A rule cannot be saved without a response.** It needs text or a playbook link that says what to do. No response means it is not an alarm.
2. **Deadband and delays** on every analog rule. Templates ship with non-zero defaults.
3. **Enable conditions** so equipment that is off does not alarm on what off looks like.
4. **Chatter detection.** Three occurrences in 10 minutes marks the alarm as chattering. It stays one row, notifies once, and shows a count. The node never disables it on its own.
5. **Flood handling.** More than 10 new alarms in 10 minutes switches notification to a digest per recipient, and the list groups by device and equipment. Critical alarms still go out singly.
6. **Stale alarms.** An alarm active for more than 24 hours is marked stale and listed for review.
7. **A monthly report** from the journal: the ten most frequent alarms, chattering and stale alarms, alarms per day, share by priority, time to acknowledge, and everything shelved or out of service. Each row links to its rule.

The thresholds are proposals drawn from common alarm management practice (ISA-18.2), not measured on a site, and are per-site settings.

### Who may change a rule

Alarm rules are edited live by a person with the right, and each change is journaled with the values before and after and a reason. They are not part of the site model’s draft and publish cycle. A nuisance alarm at night has to be fixable at once, and an alarm rule commands nothing. Two rights split the work: operators may change limits, delays and deadbands (Tune alarm limits); changing priority, class, algorithm or enable condition needs Engineer alarms ([settings-and-rights.md](settings-and-rights.md)). A site model publish that removes a point or unit lists the alarm rules it would orphan, as it does for bindings, and is refused when it would end an active Critical occurrence and the person lacks Shelve Critical ([alarm-handling.md](alarm-handling.md), “What an edit does to an active alarm”). This check lands with alarm rules themselves, at v0.5 (AIO-986): no release has both rules and publishing without it. The site model sits below this service, so `kelva-model` declares the small interface it asks before a publish and again at commit, `kelva-alarms` answers it, and `kelva-node` wires them, as the fault service does for posting a case. A publish with no answer is refused. No operation changes several rules in one act before its plan exists: bulk edit by filter (AIO-255, v0.7.1) refuses alarm rule fields, and template and bulk rule edits come with their plan at v0.10 (AIO-117). In the configuration note’s terms (AIO-17), alarm rules and route steps are operated fields, edited live and journaled; the alarm classes themselves, with what each needs acknowledged, are configuration and change through the site revision stream.

## Routing, escalation and notification

Who is told, by which channel and when is now designed in the later [notifications and escalation](notifications-escalation.md) note (AIO-426), which wins where this section differs: on-call rotas are built in (v0.9 Notify), web push is sent by the node itself, routes can name people by place (“responsible for the place”), each delivery id is unique per recipient and cannot be guessed, and SMS, voice and chat stay behind a webhook.

The list in the workspace is always the truth and needs no network beyond the site. Email and webhook are best-effort copies of it. The node never depends on a cloud service to alarm.

### Routes

A class holds a route: an ordered list of steps. Step one runs when an occurrence starts. Each later step runs after its delay if the occurrence is still unacknowledged.

| Part | Choices |
| --- | --- |
| Recipient | A person, a role, or a destination (an email address list or a webhook) |
| When | Always, or only while a named schedule from the schedules service is on or off (working hours is such a schedule), or on a day a named calendar marks |
| Which transitions | To active, back to normal, acknowledged, escalated |
| Minimum priority | A step can take only High and above, for example |

A proposed default route for the Equipment class: tell the operator role at once; after 15 minutes unacknowledged, tell the facility manager role; after 60 minutes, call the after-hours webhook. Low priority alarms outside working hours wait for a morning digest. Critical alarms ignore quiet hours. When the schedule’s value is not good, for example because the node clock is not trusted, quiet hours do not apply and every step that could run does: the route fails toward telling people.

On-call rotas are not built in the first release. A role plus a calendar covers day and night staff, and a webhook hands off to a paging service where a site has one.

### Channels

| Channel | First release | Notes |
| --- | --- | --- |
| Workspace and API event stream | Yes | Read from the journal by its id and a sequence number, so a client resumes where it stopped |
| Email | Yes | Through the site’s mail relay. Plain text with a link to the alarm. No acknowledgement by reply |
| Webhook | Yes | HTTPS POST of a JSON document, signed with a shared secret, with a timestamp and a delivery id |
| Work item | Yes | A class can open a light work item on the node (FS-17) |
| SMS, voice, chat, pager | Through a webhook | To a paging or messaging service the site already uses |
| Web push | Yes, sent by the node | Changed by the notifications note: the node sends web push itself, off until a site turns it on |
| BACnet notification out | Later | With the BACnet point mirror |

### Delivery

Each destination has its own durable queue in the node’s database, so one slow mail relay never delays a webhook or the list. This takes the per-destination queue idea from an earlier private prototype.

- A notification is written to the queue in the same transaction as the transition that caused it.
- Delivery is at least once. Every message carries a delivery id, so a receiver can drop repeats. Amended by the notifications note: the id is unique per recipient, step, repeat and channel, and random, so it cannot be guessed.
- Retries back off from 10 seconds to 15 minutes. After 24 hours a message is marked undelivered.
- A failing destination raises a Node alarm, shown in the workspace only, so a dead mail relay cannot cause a storm of mail about itself.
- Each recipient has a rate limit, proposed at 10 messages in 10 minutes, then a digest.
- A restart does not resend what was delivered.

### Webhook safety

The node sits on the building network, so a webhook is an outbound request from a trusted place. Only a person with the administration right can add or change a destination. Destinations inside private address ranges are refused unless explicitly allowed. Redirects are not followed, responses are size-capped and ignored beyond the status code, and the secret is never shown again after it is set.

### A dead node sends nothing

No alarm system can report its own death. A site can turn on a heartbeat: a signed webhook or an email on a fixed interval, so that an outside monitor notices silence. Each heartbeat carries the newest audit chain head, one of its four senders ([threat-model.md](threat-model.md), F10). This is the one notification that goes out when nothing is wrong.

## Storage, crate and language

The service is Rust, in the `kelva-alarms` crate, inside the one node binary, and stores its tables in the node store, the one SQLite file the node’s crates share for configuration, the command ledger and the journal; history is kept apart. The journal itself belongs to `kelva-base`, not to this crate. There is no separate process, broker or database.

### Tables

| Table | Holds |
| --- | --- |
| `alarm_rule` | One row per evaluated rule: subject, algorithm, settings, priority, class, response. Each change keeps the earlier row |
| `alarm` | One row per subject and condition: the three state facts, the open occurrence, counts |
| `occurrence` | Start, end, peak value, acknowledgement, source times |
| `note` | Append-only notes on an occurrence |
| `shelf` | Who, why, until when; also out of service records |
| `alarm_class`, `route_step`, `destination` | Classes, routes and where messages go |
| `outbox`, `delivery_attempt` | The per-destination queues and their history |
| `base_journal` | The journal, owned by `kelva-base` (AIO-611) and listed here because the alarm service writes to it and reads it |

Current alarm state is also held in memory for evaluation, and is written before any notification is queued.

### The journal

The journal is one append-only table for the whole node. Each entry has a sequence number, the node’s time, the source’s time where there is one, a subject id, an actor, a kind and a small body; [data-and-service-patterns.md](data-and-service-patterns.md), “One journal envelope”, has every field. Each entry carries a hash of the entry before it, so a removed or altered entry is detectable. This is the audit design the regulated-compliance decision asks for; no compliance claim is made.

The journal lives in the bottom crate, and every crate appends its own entries in the same transaction as the record they describe (decided, AIO-79). The alarm service writes alarm transitions, acknowledgements, notes, shelving, rule changes, route changes and deliveries, and reads the rest like any other reader. Command claims, model publishes and deployment promotions are journaled by the crates that own them, so nothing is copied and there is still one source of truth per fact. Readers follow the journal’s one sequence number, so nothing is missed after a restart or a slow reader.

There is no retention cap, in line with the decision that on-site history is open and uncapped. A rough size, not measured: 1,000 entries a day at about 300 bytes is near 110 MB a year. Export is a filtered read of the journal as JSON lines or CSV.

### How conditions reach the crate

Crates only depend downward, so the core cannot call the alarm service.

- **Samples:** the service subscribes to the sample stream in `kelva-points` for the points that have rules, and to nothing else. If the stream overflows, the service re-reads the latest-value table for those points and records the gap; it never judges an alarm from a stream it has fallen behind on.
- **Core conditions** (drivers, command authority, runtime host): each core crate journals its conditions in the same transaction as the change. The alarm service reads them from the journal by sequence number.
- **Sibling services** (faults, history, schedules): each declares the small interface it needs to post a condition, and `kelva-node` wires it.

### Time and restart

- Delays run on the monotonic clock. Ordering is by sequence number, never by wall time. A clock jump is journaled.
- At boot the service loads alarm state from the database. Every evaluated condition is unknown until its first good sample, and that change is silent. An alarm active before the restart and still active after it is the same occurrence, with no new notification.
- A delay that was running at shutdown starts again from zero. An alarm may be late by up to its delay after a restart; it is never raised early.
- Mirrored alarms are reconciled by the first poll of each device.

### Libraries

Candidates, to be checked against `deny.toml` when the build issues start: `rusqlite` for storage as elsewhere on the node, `lettre` for mail, and the node’s own HTTP client behind the egress guard for webhooks ([threat-model.md](threat-model.md), F6). `lettre` 0.11.26 brings `quoted_printable`, whose licence, 0BSD, `deny.toml` does not allow yet: AIO-98 adds it. Message text is built from fixed fields. There is no user template language in the first release, which removes a class of injection problems.

## With AI off and with AI on

**AI off.** Everything in this note works. Rules, classes, routes, suppression and the report are fixed logic and data. Nothing waits for, or falls back from, a model.

**AI on.** An agent reaches alarms through the API with the same permission checks as a person. What it may do is narrow on purpose.

| An agent may | An agent may not |
| --- | --- |
| Read the list, the journal and the report | Acknowledge an alarm |
| Add a note, marked as written by an agent | Shelve, or take an alarm out of service |
| Propose a likely cause and attach an alarm to a case as a proposal | Change a rule, class, route or destination |
| Propose a rule change, a shelf or a suppression for a person to accept | Send a notification on its own |
| Draft a shift handover from the journal | Clear a posted condition it does not own |

Acknowledgement means a responsible person has seen the alarm. An agent acknowledging on someone’s behalf would turn that record into something weaker, and an escalation that stops because an agent acknowledged is the failure the escalation exists to prevent.

The agent stop switch from the command authority note also stops agent proposals here. Alarm text that came from a device is passed to agents marked as untrusted field text, so a controller’s message string is never read as an instruction.

## Failure cases the tests must cover

A missed alarm and a false all-clear are both hazards, so each case below is a required test, named for the scenario.

| Case | Required behaviour |
| --- | --- |
| Value sits exactly on a limit, or moves inside the deadband | No transition |
| Value crosses and returns inside the on delay | No occurrence |
| Sample quality turns stale or down, or the device reports the point faulty, while active | Stays active, marked unknown; no clear, no new notification |
| Device goes offline with 200 points in alarm | One device alarm; point alarms counted under it; no flood |
| Device returns with the same conditions | Same occurrences continue; no re-notification |
| Node restarts while alarms are active | Same occurrences; nothing resent; delays restart from zero |
| Node restarts with messages queued | Each delivered once more at most, with the same delivery id |
| Clock steps back an hour | Delays unaffected; order unchanged; jump journaled |
| Clock jumps forward by more than the lost time limit (2 s by default) and the boot clock did not see it | Possible lost time: every point is stale until read again. When the loss is confirmed, delays also start again from the next read and the amount is journaled. Order unchanged (AIO-405; the runtime host note defines both) |
| Enable condition turns false while active | Alarm goes to suppressed with the cause; occurrence ends as suppressed, not as normal |
| Shelf ends with the condition still active | Returns unacknowledged and notifies |
| Acknowledge arrives after the occurrence ended and a new one began | Applies to the occurrence named, not the new one |
| Two people acknowledge at once | First wins; second sees who did |
| Device message text is 10 kB, or holds markup or control characters | Capped, escaped, stored as untrusted |
| Notification arrives from an unknown device or for an unbound object | Journaled, device polled if known, no alarm invented |
| Notification channel overflows | Lag is detected; affected devices are polled |
| Mail relay down for two days | Queue grows to its cap, oldest marked undelivered, Node alarm in the workspace, list unaffected |
| Webhook target resolves to a private address | Refused unless allowed |
| Site model publish removes a point with rules | Publish lists the orphaned rules; the rules stop evaluating and show as orphaned |
| Site model publish would end an active Critical occurrence | Refused with the reason unless the person holds Shelve Critical; checked again at commit against the alarms as they are then |
| Journal row altered or removed | The chain check names every break with its first and last number |
| 1,000 transitions in a minute | Evaluation keeps up; notifications collapse to digests; no transition lost from the journal |

## Open core line

Everything in this note is open core, under the decision that every single-site service is open: the alarm model, all three intakes, classes and routing, email and webhook delivery, shelving and suppression, the journal with no retention cap, export and the monthly report.

Reserved for a paid portfolio service, and not built in the open repository: one alarm console across sites, cross-site alarm benchmarking and ranking, organisation-wide audit, and a hosted notification relay.

## What this asks of the engine, library, drivers and other notes

**Engine: nothing.** Alarms use no engine instance. The node keeps taking its engine commit from the library’s `ENGINE_PIN`, and no alarm design depends on a facade call that does not exist yet.

**BACnet stack (`RB`), three asks, filed on 2026-12-19 as RB-3126, RB-3127 and RB-3128 in that order:**

1. An operations-layer stream of received event notifications, tied to the device identity the watch hub already tracks, with a signal when the channel has lagged so the node knows to poll.
2. An operations-layer acknowledge call that builds AcknowledgeAlarm from an entry of the event information read, so the node never hand-assembles timestamps.
3. One alarm sweep call that picks event information, alarm summary or property reads by what the device supports, with the request pacing the layer already applies.

**Library (`OCL`), two asks, lower priority, filed on 2026-12-19 as OCL-278 and OCL-279:**

1. When a routine with alarm outputs is added, its interface marks which outputs are alarms, with the Guideline 36 level and whether the alarm latches. The two routines in the library today have no alarm outputs, so nothing is blocked.
2. A question rather than a request: whether point dictionaries should carry suggested alarm limits per point class, so equipment templates start from shared defaults.

**Other Kelva notes:**

| Note | What this note needs from it |
| --- | --- |
| Driver binding (AIO-8) | The read half gains an alarm sweep and a notification stream per network. The write half gains acknowledge on device |
| Command authority (AIO-15) | Device acknowledgement is recorded as its own action kind with its own right. It is not a claim and holds no priority slot |
| Site model (AIO-9) | Equipment templates can carry alarm rules. Publish impact lists orphaned rules |
| Fault detection (AIO-16) | The seven-point boundary above, agreed between the two notes |
| Schedules (AIO-56) | Schedules and calendars that a route step and quiet hours can name. It posts four conditions: cannot evaluate, field schedule diverged, controller clock drift, schedule write refused. Node clock not trusted is posted once, by the node’s clock trust gate |
| API (AIO-18) | Agreed with that note: the attention list is one read operation; the event stream resumes by the journal’s id and a sequence number, and the journal keeps one sequence space so a client holds one such cursor; acknowledge, shelve and out of service are Invoke rights on named actions; a webhook body is the stream’s event shape |
| Histories (AIO-55) | Occurrences can be drawn on a trend by subject id and time. History posts its status marks and capacity conditions to the alarm service and stores no alarms itself |
| Beside an existing BMS (AIO-19) | BMS-only alarms are not reachable over BACnet. Whether to read them another way is that note’s question |

## Owner decisions needed

Each is brought as one decision card with the recommendation below, in this order.

| # | Question | Recommendation | Answer |
| --- | --- | --- | --- |
| 1 | Are point alarms a closed set of algorithms in the node, or graphs run by the engine? | A closed set of five in the node. Anything more is a fault rule or a sequence | Decided 2026-12-19: a closed set of five in the node |
| 2 | How does the node learn of alarms in BACnet controllers? | Poll each device. Use notifications only where a person has added the node as a recipient. The node never edits recipient lists in the first release | Decided 2026-12-19: poll; never edit recipient lists. Amended (owner, 2026-12-21): from v0.7 Diagnose a person may add or remove the node's own recipient entry through the alarm recipient entry device action: its own right, off until an Administrator enables it per network or device, and per device only at a site with a BMS |
| 3 | Does acknowledging on the node also acknowledge on the controller? | Off by default. A per-network setting turns it on, with its own right | Decided 2026-12-19: off by default, per network |
| 4 | How do alarms and fault cases meet? | One attention list, two kinds of record. A case posts an alarm only when someone must act within a day | Decided 2026-12-19: one list, two kinds of record |
| 5 | Are alarm rules edited live, or through the site model’s draft and publish? | Live, journaled, with separate operator and engineering rights (now Tune alarm limits and Engineer alarms) | Decided 2026-12-19: live edits, journaled, two rights |
| 6 | What bounds shelving? | A reason and an end time, default 8 hours, ceiling 7 days. Out of service is a separate right with a review date | Decided 2026-12-19: end time required, 7 day ceiling |
| 7 | May agents acknowledge or shelve? | No. Agents note and propose; people acknowledge and shelve | Decided 2026-12-19: no; agents note and propose |
| 8 | File the three BACnet stack asks and two library asks publicly? | Yes, technical content only | Decided 2026-12-19: file all five. Filed as RB-3126, RB-3127, RB-3128, OCL-278 and OCL-279 |

## Follow-up implementation issues

Cut in Linear after acceptance. A row that names its issue carries the milestone Linear holds on 2026-12-22. The owner moved the attention list and the chatter, flood and stale handling forward that day.

| Issue | Project | Milestone |
| --- | --- | --- |
| Journal: alarm entries, chain check view, export (the journal itself is AIO-79, in the bottom crate) | Site services | v0.5 Watch |
| Alarm record and the five algorithms, with full test tables | Site services | v0.5 Watch |
| Posted conditions: intake, and reading core crate conditions from the journal | Site services | v0.5 Watch |
| Mirrored BACnet alarms: sweep, mapping, priority band table | Kelva drivers | v0.5.1 Faults |
| Classes, acknowledgement, notes, and the alarm API | Site services | v0.5 Watch |
| Alarm list and detail in the workspace (the list is part of the operator workspace, AIO-175) | Web workspace | v0.5 Watch |
| Alarm rule editor in the workspace (AIO-488) | Web workspace | v0.9 Notify |
| Shelving, out of service and suppression by design (AIO-97) | Site services | v0.7.1 Commission |
| Shelve and out of service screens, with the three hidden views (AIO-939) | Web workspace | v0.7.1 Commission |
| Routes, queues, email, webhook and heartbeat | Site services | v0.9 Notify |
| Acknowledge on device as a device action through command authority (AIO-99) | Points and commands | v0.9 Notify |
| Orphaned rules in the publish impact, and the Shelve Critical refusal on a publish (AIO-986), with the first release that has alarm rules | Site services | v0.5 Watch |
| Alarm rules on equipment templates, and bulk rule edits with their plan (AIO-117) | Site model | v0.10 Sequences |
| Attention list across alarms and fault cases (AIO-100; its screens are AIO-959) | API and agents | v0.5.2 Install |
| Sequence alarm outputs from active deployments | Runtime and sequences | v0.10 Sequences |
| Chatter, flood and stale handling (AIO-102); it blocks the digests (AIO-432) of the same release | Site services | v0.9 Notify |
| The attention list grouped during a flood (AIO-987) | Web workspace | v0.9 Notify |
| The monthly alarm report (AIO-923) | Site services | v0.9 Notify |
| Agent access: notes and proposals | API and agents | v0.11 Agents |

## Amendments after the cross-feature reviews

Made on 2026-12-19, in place in the text above, by owner decision (fold the review corrections into the accepted notes). Sources: the command and safety review (C, G), the data flow review (DF), the gaps review and the loose ends doc. No owner decision of this note was changed.

1. The bad-data quality is “bad” with its cause, not “fault”, and flags stay apart from quality (DF9, DF6; AIO-179).
2. Alarm limits are stored in the point’s unit; the display unit is for the workspace only (DF11).
3. Acknowledging on a device is a device action: one ledger entry kind, sent only by command authority, still off by default and per network as decided; at a site with a BMS it is also off per device until enabled (C3; AIO-15).
4. The journal is the node’s one journal in the bottom crate, written by each crate in the same transaction as its record; the alarm service writes alarm entries and reads the rest by sequence number, with no cursor copies (DF17, decided; AIO-79).
5. The alarm tables live in the node store, the one SQLite file for configuration, ledger and journal; history is kept apart (loose ends).
6. After a sample stream overflow the service re-reads the latest-value table and records the gap (DF15).
7. Alarm rules and route steps are operated fields; alarm classes are configuration, changed through the site revision stream (DF14; AIO-17). Live rule edits stay as decided.
8. Node clock not trusted is posted once, by the one clock trust gate, not by schedules (C2; AIO-83). Configuration drift is a posted condition from the configuration service, Low by default (loose ends; AIO-90).
9. New posted conditions: BMS override state unreadable for two BMS read periods (G15; AIO-147), claim parked after repeated refusals (C1), history recording stopped for want of disk (DF16), either of the two stop switches engaged.
10. The alarm list belongs to the operator workspace, AIO-175 (gaps review; AIO-95 folded in).
11. The boundary with the fault detection note records that both notes were accepted.
12. A device’s fault flag makes a condition unknown, as stale and down do (design lead, 2026-12-19).

## What was checked and what was not

**Read in the repositories on 2026-12-19:**

- `rusty-bacnet` at `f7b6df9`: the client’s event information, alarm summary and enrollment summary reads; its event notification receiver and channel size; its AcknowledgeAlarm call; the three reads wrapped in the operations layer. The device side also implements event enrollment and notification class objects.
- `open-control-library` at `15707e3`: card severity is 1 critical to 4 info; the counts by severity across 137 fault cards; the `suppresses`, `suppressed_by`, `clusters` and `playbooks` card fields; neither routine interface has an alarm output.
- `kelva` at `7859e9d`: `kelva-alarms` is a placeholder crate; the crate layering rule.
- The accepted notes for command authority, sequence deployment, runtime host, driver binding and site model, and the owner’s decisions.

**Not checked:**

- The text of the BACnet standard, Guideline 36 and ISA-18.2. The BACnet priority bands, the Guideline 36 alarm levels and suppression idea, and the alarm management thresholds are from working knowledge and should be confirmed against the documents before they are built in.
- How many real controllers answer the event information request, and how fast. No device or simulator was queried.
- What an existing BMS does when a second console acknowledges a controller alarm.
- Any size, rate or timing figure. All are estimates.
- The licences and current versions of the candidate mail and HTTP crates.
- The fault detection note is itself a draft, so the agreed boundary can still move with the owner’s answers on either note.

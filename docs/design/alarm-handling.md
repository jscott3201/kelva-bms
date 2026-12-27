# Kelva alarm handling and its workflows (AIO-438)

Exported on 2026-12-20 from the note accepted on 2026-12-19 (AIO-438). This file is now the source: amend it by pull request.

Status: accepted by the owner on 2026-12-19 as the basis for alarm handling, with its first three owner questions answered (two as recommended; question 3 chose the node as notifier at every site). Two more followed the build lead’s review and were decided on 2026-12-20. Design only; nothing is built or measured.

**Since acceptance.** The amendments this note asks of four accepted notes (alarms and events, engineering and commissioning, fault detection, operator workspace; listed at the end) are not yet made in those files. Until they are, this note is the later one and wins where they differ, and [alarms-events.md](alarms-events.md) points here. The build lead’s review of 20 December changed four things, two by owner decision that day: acknowledging an alarm does not claim its case (A5, K8; the accepted rule stands); an edit that would end an active Critical occurrence needs the Shelve Critical right; only a complete event-information sweep ends a mirrored occurrence; and the end cause decides whether “cleared” is sent and escalation stops. It also added the cases the tests must cover, the rights for ownership acts and bounds on stored text.

## Summary

The accepted alarms note (AIO-10) set the alarm model; this note turns it into the workflows people run every day, and names thirteen gaps and nine conflicts in the accepted notes. It changes no owner decision. Five questions went to the owner as cards.

- **One lifecycle, end to end.** The ISA-18.2 states, mapped onto Kelva’s three facts (condition, acknowledgement, presentation). An occurrence closes when it is back to normal and acknowledged, or needs no acknowledgement. Every way an occurrence ends has its own named cause, so a rule edit or a suppression is never counted as a return to normal.
- **An owner on every acknowledged occurrence.** Acknowledging makes a person the owner; an occurrence acknowledged at the device has “owner unknown” from the start. Ownership passes by an act at shift handover, so an acknowledged alarm is never left with someone who went home.
- **Suppression has one table.** Eight suppression causes, with the two overlays of their own (shelved, out of service) beside them for comparison, each with who sets it, its scope, whether Critical alarms are included, and how it ends. Floods and chatter change how alarms are grouped and sent, never whether they are recorded or shown.
- **Rules carry their reasons.** Each rule records cause, consequence, response and time to respond, the ISA-18.2 rationalisation fields. Edits stay live and journaled as decided; a bulk edit shows its plan first.
- **Field alarms.** BACnet intrinsic reporting and event enrollment map field by field. Haystack has no standard alarm model, so Haystack and Modbus alarm points become State rules. Alarms that exist only in the BMS stay unread in the first release. Per kind of alarm, a site names which system notifies people.
- **Shift handover is an act.** The node builds a handover sheet from the journal; the incoming person takes over the open occurrences in one step.
- **Metrics from the journal.** The ISA-18.2 and EEMUA 191 measures, computed per site, with targets a site can edit.
- **Agents triage by proposal.** They group, rank and propose; a person accepts a bulk act in one step.
- **Work items stay light.** A record with an owner and a status, sent out by webhook, updated back through the API. Closing one never clears an alarm.
- **Notifications are the sibling note’s.** This note publishes journal facts; the notifications note decides who is told, how and when. The seam is agreed in its own section.

## Scope, sources and what is already settled

This note covers what a person does with an alarm from the moment it is raised until its occurrence closes, and what the node keeps as proof. It is design only. Who is told, by which channel and when, is the sibling note on notifications and escalation ([notifications-escalation.md](notifications-escalation.md)); the seam between the two is agreed below.

It builds on these accepted notes, now in `docs/design/` of the kelva repository, and changes none of their owner decisions.

| Accepted note or review | What this note takes as settled |
| --- | --- |
| Alarms and events (AIO-10) | Alarm, occurrence and event; three facts per alarm; four priorities; classes; three intakes; five algorithms; poll for BACnet alarms; acknowledge on device off by default; live rule edits with two rights; shelving bounds; agents never acknowledge or shelve |
| Fault detection (AIO-16) | Case states; a case posts an alarm only when someone must act within a day (severity 1 and 2 by default); acknowledging that alarm means seen; agents may triage cases of severity 3 and 4 under a grant |
| Operator workspace (AIO-175) | The attention list and its order; always-visible counts; “since you were last here” with a per-person bookmark and the shift note |
| Operator’s day review (O1, O4) | “In maintenance” on equipment and “taken out of use” on a point; manual points can alarm |
| Engineering and commissioning (AIO-176) | “In commissioning” sets the unit’s alarms out of service, routed only to the job’s team |
| Beside an existing BMS (AIO-19) | Each system keeps its own alarms; the node does not read alarms that exist only in the BMS in the first release; the site picks one notifier per kind of event |
| Troubleshooting toolbox | Device health transitions are journaled, damped |
| Outage and timing | Alarm delays restart from the next read after lost time; the VM clock profile raises a High node alarm |
| Specialist agents | The Alarm watch role ships at v0.11 (owner, 2026-12-24); it notes, remarks and proposes only |
| Design theme review | The theme’s attention list must show condition, presentation, the three list groups and class |

**Sources read for this note.** The standards themselves were not read. ISA-18.2 and EEMUA 191 figures come from the article [Alarm management by the numbers](https://d1-live.emerson.com/documents/automation/article-alarm-management-by-numbers-deltav-en-38292.pdf) (March 2016), which says its targets are drawn from EEMUA 191, ISA-18.2 and IEC 62682. The chapter list of EEMUA 191 is from its fourth edition contents page, published by EEMUA (November 2024). BACnet Notification Class properties are from the page [Notification Class](https://docs.chipkin.com/protocols/bacnet/objects/notification-class/), and suggested priority ranges from a controller vendor’s help page, not linked because its address names the vendor. Haystack’s lack of an alarm model is from four Project Haystack forum threads, cited where used.

## The alarm lifecycle end to end

An alarm moves through four list states, and three overlays sit on top of them without stopping evaluation. The list states follow the ISA-18.2 state model as it is commonly drawn (the standard’s text was not read): normal, active unacknowledged, active acknowledged, and returned to normal unacknowledged.

*Diagram: An occurrence closes only when it is back to normal and nothing is owed (alarm lifecycle · 4 list states, 3 overlays)*

An alarm whose class owes no acknowledgement on return, such as Low, goes straight from active unacknowledged to normal when it clears.

### States, mapped to the three facts

| List state | Condition | Acknowledgement | In the attention list |
| --- | --- | --- | --- |
| Normal | normal | none open | No |
| Active, unacknowledged | active | unacknowledged | Yes, first group |
| Active, acknowledged | active | acknowledged, with an owner | Yes, second group |
| Cleared, unacknowledged | normal | unacknowledged, where the class requires acknowledgement on return | Yes, third group |
| Unknown (a mark on the state above it, not an overlay) | unknown: the input is not trustworthy | unchanged | Stays where it was, marked unknown |

| Overlay | Set by | Evaluation | Notifications | Where it shows |
| --- | --- | --- | --- | --- |
| Shelved | A person, with a reason and an end time | Continues, journaled | None | Shelved view and its count |
| Suppressed | A named cause (next section) | Continues, journaled, except where the cause is the enable condition | None, except that “in commissioning” notifies the job’s team only | Suppressed view and its count |
| Out of service | A person with its own right, with a review date | Continues, journaled | None | Out of service view and its count |

### Transitions

| From | Event | To | Who | Journal entry |
| --- | --- | --- | --- | --- |
| Normal | Condition true for the on delay | Active, unacknowledged; a new occurrence opens | The service, or the owning service for posted and mirrored alarms | `alarm.raised` |
| Active, unacknowledged | Acknowledge | Active, acknowledged; the person becomes owner (“owner unknown” when acknowledged at the device) | A person with the right, or the device | `alarm.acknowledged` |
| Active, either | Condition false for the off delay | Normal, or Cleared unacknowledged if the class requires it | The service | `alarm.cleared` |
| Cleared, unacknowledged | Acknowledge | Normal; the occurrence closes | A person | `alarm.acknowledged`, `alarm.occurrence_closed` |
| Cleared, unacknowledged | Condition true again | Active, unacknowledged; the old occurrence closes as superseded, a new one opens | The service | `alarm.occurrence_closed`, `alarm.raised` |
| Any | Input not trustworthy | Same state, marked unknown; no occurrence change | The service | `alarm.unknown_entered`, `alarm.unknown_left` |
| Active, acknowledged | Pass to, or take over | Same state, new owner | A person with the right for that act (“Ownership”) | `alarm.owner_changed` |
| Any | Note added | Same | A person or an agent | `alarm.note_added` |
| Any | Shelve, unshelve, shelf ends | Overlay on or off | A person; the clock for the end | `alarm.shelved`, `alarm.unshelved` |
| Any | Suppression cause on or off | Overlay on or off | The cause’s owner | `alarm.suppressed`, `alarm.unsuppressed` |
| Any | Out of service, return to service | Overlay on or off | A person with the right | `alarm.out_of_service`, `alarm.returned_to_service` |
| Active, either | Rule edited so the condition no longer holds | Occurrence ends with cause “rule changed”. For an active Critical occurrence the edit, and any other act that would end it (below, “What an edit does to an active alarm”), needs the Shelve Critical right, or it is refused with the reason (owner, 2026-12-20) | The editor’s act | `alarm.rule_changed`, `alarm.cleared` with the end cause |

When an overlay ends and the condition is still active, the occurrence returns to the list unacknowledged and is notifiable again, as the accepted note says for shelving. This now applies to all three overlays.

### How an occurrence ends and closes

An occurrence **ends** when its condition stops being active, and **closes** when nothing more is owed on it. Each end carries one cause from a closed list, so metrics and audit never mistake a suppression or an edit for a recovery. The `alarm.cleared` entry carries the cause, and the notifications planner reads it: only “returned to normal” and “mirrored normal” send “cleared” and stop escalation as a recovery. Any other cause sends “ended: rule changed, by X” (or the cause’s own words), and its effect on escalation is in the seam below.

| End cause | Meaning | Counts as a return to normal in metrics |
| --- | --- | --- |
| Returned to normal | The condition was evaluated false for the off delay | Yes |
| Suppressed | The enable condition turned false, or another suppression cause ended evaluation | No |
| Rule changed | A rule edit made the condition false | No |
| Rule removed | The rule was deleted or orphaned by a model publish | No |
| Cleared by owner | A posted condition was cleared by the service that owns it, such as a case moving to re-test | No: like the message, which says “ended”, not “cleared”. A case closed verified after its re-test is counted as a recovery on the case, in the fault metrics |
| Mirrored normal | The field device reported NORMAL | Yes |

An occurrence closes when it has ended and either it is acknowledged, its class needs no acknowledgement on return, or a new occurrence superseded it. A superseded occurrence closes unacknowledged and says so; its acknowledgement is not carried to the new one.

### Proof after a fix, and testing a rule

Alarms do not get the fault service’s re-test states: the condition itself is live, so “back to normal” is already evidence. One gap remains. A low airflow alarm whose enable condition is “fan proven on” ends as suppressed when someone turns the fan off to fix it; nothing then proves the fix. The node therefore shows **proven normal** on an alarm once its rule has evaluated normal, with its enable condition true, for a set time after the last occurrence ended. The proposed default is one hour or three times the off delay, whichever is longer. A work item linked to the occurrence shows “not yet proven” until then. This is a display, not a state, and it never blocks closing.

**Testing a rule** is a separate act. A person with the Engineer alarms right enters a test value for the rule’s input inside the alarm service. The rule runs on that value, without delays if the person chooses, and opens a test occurrence marked as a test. Nothing is written to equipment. The person picks whether the test also goes through the route, where every message is marked as a test. Test occurrences need acknowledgement like real ones and are excluded from every metric and from flood counts. A test is a record of its own (an occurrence of the `al_` alarm, marked test, with its test value and who ran it): it never writes the live alarm’s facts, never reaches the latest-value table, and is refused while the real alarm is active. A site may set a test interval for Critical rules, proposed at 12 months, after which the rule is listed as “test due”.

## Suppression in detail

Eight suppression causes can quiet an alarm, and the two overlays of their own (shelved, out of service) are listed beside them for comparison; every one is recorded, named on the alarm and counted where people can see it. None of them stops the journal. Floods and chatter are not in this list: they change how alarms are grouped and sent, never whether an alarm is recorded or shown.

| Cause | Set by | Scope | Critical included | Evaluation | Ends |
| --- | --- | --- | --- | --- | --- |
| Enable condition false or settling | The rule | One rule | Yes | Not evaluated; occurrence ends as suppressed | By itself |
| Input not trustworthy (the unknown mark) | Sample quality | One rule | Yes | Holds the last state; no transition | First good sample |
| Device or network down | The driver’s posted condition | The device’s points; a network’s devices | Yes, counted under the device row | Points go unknown | Device or network back |
| Upstream condition (cascade) | The rule names one condition one `feeds` hop up | One rule | No | Continues; not shown or sent | Upstream condition clears |
| In maintenance | An operator, with an end time (4 h default, 7 days at most) | One unit of equipment, its Medium and Low alarms; High stays live, as the accepted note implies | No, unless a person with the Shelve Critical right names them (owner, 2026-12-19) | Continues | End time or a person |
| Taken out of use | An operator, with a review date (7 days default) | One point’s rules | Yes, with the warning below | Input judged invalid | A person; flagged past review |
| In commissioning | An engineer, with an end date (30 days default, 90 at most) | One unit of equipment | Yes | Continues; sent only to the job’s team | Sign-off, a person or the date |
| Folded under a case | A person attaching the alarm to a case | One alarm | No: Critical keeps notifying | Continues | The case closes, is dismissed or snoozed |
| Shelved (an overlay of its own) | A person, with a reason and an end time (8 h default, 7 days at most) | One alarm | Only with the Shelve Critical right | Continues | End time or a person |
| Out of service (an overlay of its own) | A person with its own right, with a review date | One alarm | Yes | Continues | A person |

Two rows need a word. **Taken out of use** suppresses a point’s alarms by owner decision O1. Where that point feeds a Critical rule, the dialog names the rule, and the Now page lists “Critical alarm not watching” for it every day until the point is back in use. **In commissioning** is written in the accepted note as “out of service, routed to the job’s team”, which contradicts out of service meaning “sends nothing”. This note makes it its own cause, “commissioning”, so out of service keeps one meaning (conflict K6). The accepted note’s sentence that Critical alarms are suppressed only by the first three causes is superseded by this table: taken out of use and out of service include Critical, and in commissioning routes Critical to the job’s team (conflict K9).

### Floods

A flood is on when more than 10 new alarms are raised across the site in 10 minutes. It ends after a 10-minute window with fewer than 5 new alarms, the end rule EEMUA 191 is quoted as using in the article *Alarm management by the numbers* (Sources, above). The accepted note had a start rule and no end rule (gap A2). Only alarms that are shown count: suppressed, shelved and out of service alarms do not start a flood.

While a flood is on:

- the alarm service journals `alarm.flood_on` with the **first-out**: the first occurrence of the flood, marked on its row, because the first alarm is often the cause;
- the attention list switches to grouped rows by device, then equipment, with counts, and the first-out on top;
- the notifications note sends a digest per recipient instead of single messages; Critical alarms still go out one by one;
- nothing is suppressed, delayed or dropped from the journal.

At `alarm.flood_off` the service writes a flood summary: start, end, count, first-out, the ten largest sources and how many are still active. It appears on the shift handover sheet and in the monthly report.

### Chatter, fleeting and stale alarms

- **Chattering:** three occurrences of one alarm in 10 minutes, as accepted. It stays one row with a count and is sent once (`alarm.chatter_on`). It ends after 60 minutes with no new occurrence (`alarm.chatter_off`); the accepted note had no end (gap A3). The common process-plant test is three in one minute; building alarms move slower, so 10 minutes stays the default (conflict K2).
- **Fleeting:** an occurrence that ends within one minute. Counted in the report, never acted on by the node.
- **Stale:** active for more than 24 hours, as accepted. Marked, and listed on the handover sheet with its owner.

The node never disables a nuisance alarm by itself. The report names the alarm and the likely fix (a delay, a deadband, an enable condition), and an agent may propose that edit.

### Cascades and root cause

The node suppresses only along relations it holds as facts, in line with the fault note’s decision to group only by declared relations. Four tools do the work:

1. **Roll-up by the communication tree.** A network down rolls up its devices; a device down rolls up its points. This is two levels, and it is topology, not inference.
2. **One upstream hop.** A rule may name one condition on the same unit or one `feeds` hop up, as accepted. A chilled water plant trip quiets the air handler’s discharge temperature alarm, not the 40 zone alarms behind it; those wait for the flood view and the first-out.
3. **First-out** in a flood.
4. **Fault clusters** for cases, owned by the fault service.

Longer chains along `feeds` are a later step, once sites show how far one hop falls short. An agent may write a likely cause as a note or propose an upstream link for a rule; it never suppresses.

## Priorities, classes, and how alarms and fault cases relate

Priority says how soon a person must act and is set on the rule; class says who is told and what must be acknowledged. Both stay as accepted. This section adds how a priority is chosen, a target for how priorities should spread, and the one-row behaviour of a case that holds an alarm.

### Choosing a priority

ISA-18.2 sets priority from two things: how bad the consequence is if nobody acts, and how long there is to act. The rule editor shows this grid as guidance and records both answers with the rule (the rationalisation fields in the next section). It does not force the result.

| Time to act before the consequence | Minor: comfort or energy only | Major: occupants affected, or equipment damage likely | Severe: a critical space lost, or property at risk |
| --- | --- | --- | --- |
| Under 10 minutes | High | Critical | Critical |
| Under 1 hour | Medium | High | Critical |
| Within the shift | Low | Medium | High |
| Next working day | Low | Low | Medium |

The monthly report shows how annunciated alarms spread across the four priorities against a site target. The process-industry rule of thumb is about 80 % low, 15 % medium and 5 % high across three priorities. For Kelva’s four, the proposed default target is Low and Medium together about 80 %, High about 15 %, Critical 5 % or less. These are approximate and a site edits them.

### BACnet priority bands

The accepted default maps a mirrored alarm’s priority 0 to 63 to Critical, 64 to 127 to High, 128 to 191 to Medium and 192 to 255 to Low. A controller vendor’s published engineering help suggests these groups: life safety 0 to 31, property safety 32 to 63, supervisory 64 to 95, trouble 96 to 127, other higher 128 to 191, other lower 192 to 255 (not linked here, because its address names the vendor). It does not say they come from the standard, and the standard’s text was not read. The accepted bands sit on the same edges, so they stand, with two notes:

- **Trouble (96 to 127) lands in High.** Trouble is mostly communication and sensor faults. A site with many of them should move that band to Medium in its table (conflict K7, a default to watch, not a decision).
- **Life safety (0 to 31)** shows as Critical, with a fixed line on the row: the node is not a life safety panel. The node never acknowledges a life safety band alarm on the device, whatever the network setting.

### Classes

A class holds, in full:

| Field | Meaning | Owner |
| --- | --- | --- |
| Acknowledge on raise | Whether the active transition needs acknowledgement | This note |
| Acknowledge on return | Whether a cleared, unacknowledged occurrence stays listed until acknowledged | This note |
| Note required | Whether acknowledgement needs a note | This note |
| Response | Default response text or playbook link, where the rule has none | This note |
| Work item policy | None, offered, or opened for priorities at or above a set level | This note |
| Route | The id of a route; routes, rotas and quiet hours are notification objects | Notifications note |

The shipped classes stay Equipment, Comfort, Energy, Communications and Node, with the accepted defaults: Critical and High need acknowledgement on return, Medium while active, Low none. Classes stay configuration, changed through the site revision stream.

### A case that holds an alarm shows as one row

The accepted boundary says a case and its posted alarm show as one row carrying the acknowledgement state, and both accepted notes already say what acknowledging that alarm means: it means seen, and does not assign, accept or close the case ([alarms-events.md](alarms-events.md), the fault boundary, item 4; [fault-detection.md](fault-detection.md), the posted alarm). That stands (owner, 2026-12-20; conflict K8). On such a row, **Acknowledge** acknowledges the alarm occurrence only, and escalation of the case by time is unchanged. The row also offers **Acknowledge and take**, which records two separate acts by the same person: the alarm acknowledgement in the alarm service, then the case move from New to Acknowledged in the fault service. Each service writes only its own tables; if the second act fails, the first stands and the row says the case is still New.

| Case state | Its posted alarm |
| --- | --- |
| New | Active, unacknowledged and escalating; or acknowledged by a person while the case stays New and unowned |
| Acknowledged, Diagnosed, In work, Fix claimed | Active, acknowledged; the alarm owner and the case owner are each set by their own act and may differ |
| Re-test | Ends, cause “cleared by owner”; listed under the case as waiting for proof |
| Closed, verified | Closed; the recovery is counted on the case |
| Closed unverified, Dismissed, Snoozed | Closed; counts as suppressed, not as a return to normal |
| Reopened | A new occurrence, unacknowledged |

After a plain Acknowledge the row shows the alarm acknowledged by that person and the case New and unowned.

Cases with posted alarms also meet the agent decisions (K3). An agent may acknowledge, snooze and dismiss cases of severity 3 and 4 under a grant, and may never acknowledge an alarm. A case of severity 3 posts an alarm if a site sets it to, and an agent’s snooze or dismissal would then clear that alarm. Decided by the owner on 2026-12-19: an agent may triage a case only while it holds no posted alarm, and proposes otherwise.

## Alarm rules: authoring and live journaling

Rules stay edited live and journaled, with the two rights the owner decided, Tune alarm limits and Engineer alarms ([settings-and-rights.md](settings-and-rights.md)). This section adds what a rule records about itself, how a rule is written in each place it can be written, and what an edit does to an alarm that is already active.

### What a rule records

ISA-18.2 asks every alarm to be justified once, in a master alarm database. On the node that database is the rule table itself, and each rule carries the answers.

| Field | Required | Example |
| --- | --- | --- |
| Algorithm and settings | Yes | Out of range, high 28 °C, deadband 0.5 K, on delay 10 min |
| Enable condition | No | Supply fan proven on, settle 5 min |
| Priority and class | Yes | Medium, Comfort |
| Response | Yes, as accepted | “Check the zone’s damper and reheat valve; see playbook VAV low flow” |
| Cause | No; shown when filled | Damper stuck, reheat valve failed open |
| Consequence if ignored | Yes for Critical and High | Occupants too warm; complaint within the hour |
| Time to act | Yes for Critical and High | Under 1 hour |
| Upstream condition | No | The air handler’s supply fan failure |
| Source | Set by the node | Template “VAV reheat”, edited on site; or written by hand; or proposed by an agent and accepted |

The node ships a default **site alarm philosophy** as a settings page: the four priorities with their response times, the grid above, the classes and the metric targets. It prints as one page for the owner’s file. A site edits it as configuration. It is the short version of the philosophy document ISA-18.2 asks for, not a replacement for one.

### Where a rule is written

| Place | Who | How it lands |
| --- | --- | --- |
| One rule: through the API from v0.5 (AIO-656), and on the point page from v0.9 with the rule editor (AIO-488) | Operator for limits, delays and deadbands; engineer for the rest | Live, journaled, with a reason |
| An equipment template (v0.10, AIO-117) | Engineer | Proposed for each unit the template is applied to; a person accepts, singly or in bulk |
| A selection of points or units (v0.10, AIO-117) | Engineer | A bulk edit of alarm rules: a plan first, then one act with a group id. The site model’s bulk edit (v0.7.1, AIO-255) refuses alarm rule fields |
| A manual point (O4) | As for one rule | The same five algorithms; “no data” means a round was missed |
| A Haystack or Modbus alarm point | Engineer | A State rule on the bound point (next section) |
| A file pack (AIO-260) | Engineer | Imported as templates, then applied as above |
| An agent | Never writes | Proposes a rule or an edit; a person accepts it in one step |

### The plan before a bulk edit

A bulk edit, an accepted template, or an edit to a class shows a plan before it lands: how many rules change, and which active alarms would end, start or change priority because of it. The plan is the same one the site model shows before a publish. A single-rule edit by an operator shows its effect inline (“this alarm would clear”) and needs no separate plan.

### What an edit does to an active alarm

- **Limits, delays and deadbands** take effect at the next evaluation. If the condition no longer holds, the occurrence ends with cause “rule changed”, not “returned to normal” (gap A1). If it newly holds, the on delay applies as for any raise.
- **Priority or class** change applies to the open occurrence at once and is journaled on it. A raise in priority re-runs routing for the new priority; a drop does not recall messages already sent.
- **Algorithm or point** is a new rule: the old one’s occurrence ends as “rule removed” and the new one starts unknown.
- **Revert** is an edit back to an earlier version, picked from the rule’s history, with a reason.

Every act that would end an active Critical occurrence needs the Shelve Critical right, or it is refused with the reason (owner, 2026-12-20): a change of limits, delays or deadbands, of algorithm or point, a delete, a revert, a template or bulk edit, a model publish that would orphan the rule, and a dismissal, snooze or hand close of the case that posted it. The plan before a bulk edit, a template or a publish lists the active Critical occurrences it would end, and the act is refused unless the person holds the right. For a publish this lands at v0.5 with the rules themselves (AIO-986); templates and bulk rule edits do not exist before their plan does (AIO-117, v0.10).

### Drift from the template

A rule edited away from its template’s defaults is listed in a “changed from template” view, in the same way the operator’s day review gave setpoints a “changed from commissioned” list. Applying a newer template version proposes the change per unit and never overwrites a local edit without showing it.

### The journal of a rule

Every change writes `alarm.rule_changed` with the values before and after, the reason, the person, the right used and the origin (local or routed). The ISA-18.2 measure “unauthorised changes” is zero by construction, because no change lands without a right; the report shows rule changes by right and by person instead.

## Field alarm sources: BACnet, Haystack and the BMS

BACnet controllers are the only field source the node mirrors in the first release. Haystack and Modbus have no alarm state to mirror, so their alarm points become State rules. Alarms that exist only in the BMS stay unread, and the site names one system to notify people for each kind of alarm.

### BACnet intrinsic reporting and event enrollment, field by field

Both kinds of BACnet alarm look the same to the node: an object with an event state, per-transition acknowledgement and timestamps, reporting through a Notification Class. The accepted mapping stands; these are the properties it reads and what each becomes.

| BACnet property | Where | What the node does with it |
| --- | --- | --- |
| Event\_State | Both | normal, active (with the detail), or unknown for FAULT |
| Acked\_Transitions | Both | Three flags: to off-normal, to fault, to normal. The first and last become “acknowledged at the device” on the matching transition; the fault flag is shown, never asked of a person |
| Event\_Time\_Stamps | Both | Source time per transition, kept beside the node’s own time |
| Event\_Message\_Texts | Both | Untrusted field text: capped, escaped, passed to agents marked as such |
| Event\_Enable | Both | Which transitions the device reports at all; a transition the device does not report is shown as “not reported by device” |
| Event\_Detection\_Enable false, or Event\_Algorithm\_Inhibit true | Both | Shown on the mirrored alarm as “suppressed at the device”. It is the device’s setting, not one of the node’s suppression causes |
| Notify\_Type | Both | ALARM is an alarm; EVENT is journaled only |
| Notification\_Class | Both | Read once per device scan; the class’s Priority array (one per transition) goes through the band table, Ack\_Required sets what the device expects |
| Object\_Property\_Reference | Event Enrollment | The watched object. If it is bound to a point, the alarm’s subject is that point; if not, the enrollment itself, under the device |
| Event\_Type and Event\_Parameters | Event Enrollment | Shown read-only as the device’s rule (“out of range, high 30.0”), as untrusted text; the node never edits it |

The event information read lists only objects that are not normal or have unacknowledged transitions. Only a complete event-information sweep ends a mirrored occurrence: an object that drops off the list of a sweep that read every page is treated as normal and acknowledged at the device, and the node’s open occurrence ends as “mirrored normal”. A failed, partial or fallback sweep (a page that timed out, a truncated answer, a failed poll, or the alarm summary, which lists only objects out of normal) ends nothing and marks the device’s mirrored alarms unknown until the next complete sweep. The node never asks a person to acknowledge a fault transition, and never sends an acknowledgement for a life safety band alarm.

**Who acknowledged at the device** stays unknown in the first release, as accepted. The BACnet stack the node uses already carries the audit services (audit notifications and audit log queries, Clause 21). Where a controller or the BMS keeps an audit log, a later release could read who acknowledged there. Whether field devices report it was not checked (gap A9).

### Haystack and Modbus

Project Haystack has no standard alarm model. An `alarm` tag was proposed in 2011 and again in 2018 without a recorded outcome ([forum topic 36](https://www.project-haystack.org/forum/topic/36)); a 2016 request for fault and alarm tags was called “a huge can of worms” ([topic 419](https://project-haystack.org/forum/topic/419)); and in 2021 a maintainer wrote that alarm acknowledgement “isn’t a standard Op in the Haystack REST API” ([topic 882](https://www.project-haystack.org/forum/topic/882)). Some servers add their own alarm operations.

So a Haystack or Modbus alarm point, a Boolean or a status bit that a controller sets, is read as an ordinary point and gets a **State rule**. Site model classification proposes that rule when it classes a point as an alarm point (Brick has alarm point classes), with a template’s priority and response. The person accepts it. Reading a Haystack server’s own alarm list through a vendor’s operation is a driver capability the driver model already names (`alarms.mirror`); it is not in the first release.

### Alarms that exist only in the BMS, and who notifies

The node does not read the BMS’s own alarms in the first release, as accepted. What the beside-a-BMS note left to this note is who notifies people, so nobody is paged twice. The node keeps one setting per kind of alarm: which system notifies.

| Kind of alarm | No BMS on site | With a BMS (default decided by the owner, 2026-12-19) |
| --- | --- | --- |
| Mirrored controller alarms | The node | The node. A site may set it to the BMS, and the node then shows them, marked “the BMS notifies”, and sends nothing |
| The node’s evaluated rules | The node | The node |
| Posted conditions: node health, drivers, command authority, runtime, sequences | The node | The node |
| Fault cases that post an alarm | The node | The node |

A “the BMS notifies” alarm still appears in the list, counts in every metric, and can be acknowledged on the node, locally. When someone writes an evaluated rule on a point whose controller already alarms on the same object, the editor says so and asks whether the BMS already notifies for it.

Because the node notifies for controller alarms by default, people can be told twice at a site whose BMS also notifies for them. Commissioning beside a BMS therefore adds one line to the handover checklist: either the BMS’s notices for controller alarms are turned off, or this setting is changed to the BMS. Until one is done, the node page shows “controller alarms may be notified twice”. Many sites have no BMS at all: there the node is the only notifier, the setting never needs touching and the warning never shows, because it appears only where the site records a BMS.

Where the node is the only supervisory system, it is also the console of record for controller alarms. Nobody else will acknowledge them at the device, so commissioning at such a site offers to turn on acknowledgement at the device for each network. That is the accepted per-network setting, still off until someone with its right turns it on, and still never used for a life safety band alarm.

## Shift handover

Handover becomes an act on the node: the outgoing person hands over a sheet the node builds from the journal, and the incoming person takes over the open occurrences in one step. The accepted “since you were last here” summary and shift note stay, and a site with one person and no shifts never needs the act.

### Ownership

Acknowledging an occurrence makes the person its owner; an occurrence acknowledged at the device has “owner unknown” from the start, and is flagged under that name. Ownership moves only by an act, journaled as `alarm.owner_changed`. Each act is its own operation in the API, `alarm.pass_to`, `alarm.take_over` and `alarm.hand_over`, all under the one right Acknowledge and ownership of the rights register ([settings-and-rights.md](settings-and-rights.md)), held by the roles that hold it for the alarm’s class:

- **Pass to**: the owner hands one or more occurrences to a named person.
- **Take over**: a person takes occurrences from their owner. At handover this takes everything the outgoing person owns, in one act with a group id; the incoming person can leave single rows behind.

Ownership never restarts or pauses escalation; that was agreed with the notifications note. Nothing moves ownership by itself. An acknowledged occurrence still active after 12 hours (a site setting) is flagged on the Now page with its owner’s name (or “owner unknown”), so an alarm acknowledged by someone who went home is visible to whoever is on.

### The handover sheet

The outgoing person presses “Hand over” on the Now page. The node builds the sheet for the span since the last handover, or the last 12 hours if there was none. It is a report in the one report view, so it prints and exports, and the API returns the same document.

| Section | What it lists |
| --- | --- |
| Open now | Active alarms by priority, with owner and age; unacknowledged first; stale alarms marked |
| Ending soon | Every window that ends in the next 12 hours: shelves, maintenance marks, timed overrides, out-of-use reviews, remote access windows and schedule one-offs, read through one query ([schedules-calendars.md](schedules-calendars.md), “Time across the node”) |
| Standing exceptions | Counts and lists of out of service, in commissioning, taken out of use and suppressed alarms; any “Critical alarm not watching” |
| What happened | Alarms raised and cleared by priority; each flood with its summary and first-out; chattering alarms; cases opened and closed |
| Work | Open work items and cases owned by the outgoing person |
| Shift note | Written by the outgoing person, journaled with their name |

The outgoing person names the incoming person or role. The incoming person reads the sheet and presses “Take over”. The handover record keeps who gave it, who took it, when, and the sheet’s journal range, so the next sheet starts where this one ended.

If nobody takes over, for example at a site unstaffed at night, the sheet stays open, ownership stays where it was, and the next person to sign in sees it at the top of the Now page, and at the top of Open work for an engineer who lands there ([operator-workspace.md](operator-workspace.md), “Open work”).

### With AI on

The Alarm watch agent may write a short paragraph above the sheet, labelled as the agent’s and citing its rows, exactly as the morning brief sits above “since you were last here”. It may suggest which occurrences need a word in the shift note. It never hands over or takes over, because ownership is a person’s.

### On the phone

The phone alarm page in the notifications note offers this note’s acts only, the same list there: acknowledge, add a note, pass to and take over. The handover sheet is the same responsive page, stacked.

## Alarm metrics

The node computes the ISA-18.2 and EEMUA 191 style measures from the journal, per site, and shows each against a target and an action limit the site can edit. The defaults below are figures the article *Alarm management by the numbers* gives as typical, drawn from those standards for process plants; the table’s layout and wording are this note’s own, not a standard’s table. A building has fewer operators and slower physics, so they are a starting point, not a pass mark.

### What is counted

- **Annunciated alarms only**: occurrences that were shown and notifiable when raised. Suppressed, shelved, out of service, commissioning and test occurrences are counted in their own rows, never in the rates.
- **Per site**, treated as one operating position in the first release. A later release may split by building or by a person’s area.
- Mirrored alarms the BMS notifies for are counted like any other, because they still land on someone.

### The measures

| Measure | Target | Action limit |
| --- | --- | --- |
| New alarms per day | Under 288 | Over 432 |
| New alarms per hour | Under 12 | Over 18 |
| New alarms per 10 minutes | 1 to 2 | Over 3 |
| Share of 10-minute periods with more than 10 alarms | Under 1 % | Over 5 % |
| Most alarms in any 10 minutes | 10 or fewer | Over 10 |
| Share of time in flood | Under 1 % | Over 5 % |
| Share of all alarms from the ten most frequent | Under 1 % to about 5 % | Over 20 % |
| Chattering and fleeting alarms | 0 | Over 5 |
| Stale alarms (active over 24 h) on any day | Under 5 | Over 5 |
| Priority distribution | Low and Medium about 80 %, High about 15 %, Critical 5 % or less | Low and Medium under 50 %, or High over 25 % |

Kelva adds measures the standards leave to each site, because a building’s alarms are often answered by someone away from a console:

| Measure | Why |
| --- | --- |
| Time to acknowledge, median and 90th percentile, per priority, against the priority’s response time | Shows whether the response times in the philosophy are real |
| Share acknowledged within the response time, per priority | The one figure an owner asks for |
| Escalations that reached their second and third steps | Read with the notifications note’s delivery figures |
| Alarms per unit of equipment, worst ten | The bad actors, by place rather than by rule |
| Shelved and out of service: count, longest, past review | ISA-18.2 asks these be watched |
| Rule changes by right and by person | Stands in for “unauthorised changes”, which is zero by construction |

### Where people see them

- **Monthly alarm report** (accepted, AIO-923) carries every measure above, with each row linked to its rule or unit.
- **A tile on the site summary**: alarms per day this week against target, and acknowledged within response time.
- **The handover sheet** carries the shift’s flood summaries and stale alarms.

Each measure is one read operation on the node, so an outside tool gets the same figures. Agents read them and may propose fixes; they never change a target.

## Agent triage within bounds

Agents triage alarms by proposal: the Alarm watch role groups, ranks, explains and drafts, and a person accepts a whole group in one step. The owner decided agents never acknowledge or shelve an alarm; this note keeps that, and the owner confirmed it on 2026-12-19 after cases were given wider agent triage.

### What Alarm watch does

| Work | How it reaches a person | Record |
| --- | --- | --- |
| Group alarms that look like one event, citing the device roll-up, the upstream link, the first-out or a shared case | A group in the agent’s panel; the list’s own order is never changed | Agent note on each occurrence |
| Write a likely cause from device health, the toolbox’s trace and declared relations | A note, labelled as the agent’s | `alarm.note_added`, actor the agent |
| Propose a bulk acknowledgement of a group | One proposal, with the AI-off limits: at most 50 rows, never a Critical row. The rows are shown to the person, who accepts it, and each row is acknowledged as that person’s act. A proposal that holds a Critical row, holds more than 50 rows or has expired is refused | Proposal record; acknowledgements by the person, each linking the proposal |
| Propose a shelf, an out of service, a rule edit, an upstream link or a template change | One proposal with the exact change and its plan | As above |
| Propose attaching an alarm to a case | One proposal | As above |
| Tell the operator what is worth a look, on an alarm or on anything else | A remark on the Now page, inside the row of the alarm it is about; by a message only within the rules of [assistant-and-operator.md](assistant-and-operator.md) | Remark record |
| Draft a work item | A draft a person sends | Work item in draft, author the agent |
| Draft the handover paragraph | Labelled, above the sheet | Agent note on the handover record |
| Read metrics and the report and propose fixes for the worst offenders | Proposals as above | As above |

### Bounds

- **Never** acknowledge, shelve, take out of service, pass or take over ownership, change a rule, class, target or the philosophy, or clear a posted condition.
- **No agent act stops an escalation**, because only acknowledgement and the presentation overlays stop it and agents set none of them.
- **Cases that hold an alarm.** An agent may acknowledge, snooze or dismiss a case of severity 3 or 4 under a grant (owner decision on the fault note), but only while the case holds no posted alarm. Otherwise it proposes. This closes conflict K3 (owner, 2026-12-19).
- **Proposals expire** when the occurrence they are about closes, or at the site’s lifetime for a proposed act, 24 hours at most ([agent-tools.md](agent-tools.md)), whichever is first, so a person never accepts advice about a state that has passed.
- **Pace.** At most one agent note per occurrence per hour unless a person asks for more, so a flood does not become a flood of notes.
- **Untrusted text.** Device message text and point names reach the agent marked as field text, never as instructions.
- **Stop agents** withdraws agents’ open proposals (the rule for the whole node since 2026-12-21, [agent-tools.md](agent-tools.md)) and ends notes and drafts at once.

### Counting what agents did

An acknowledgement made by accepting an agent’s proposal is the person’s act and links the proposal. The monthly report shows the share of acknowledgements and shelves that came through proposals, and how many proposals were rejected, so a site can see whether the agent helps or adds noise.

## Work items and webhooks (FS-17)

A work item is a light record that says who will fix something and where that stands; it is not a work order. It can be sent to a maintenance system by webhook and updated from there through the API. Closing a work item never clears an alarm or closes a case: the condition and the re-test decide those.

### The record

| Field | Meaning |
| --- | --- |
| Id | `wi_`, from the id register |
| Title and description | Prefilled from the alarm or case, editable |
| Subjects | One or more links: an alarm occurrence, a case, a unit, a point, a comfort call |
| Assignee | A person, a role, or an outside system destination |
| Company | Who does the work, from the site’s list (“Companies” below). Optional; “not set” is counted as such in the site summary (owner decision of 2026-12-21, AIO-947) |
| Due | Optional; prefilled from the priority’s response time where raised from an alarm |
| Outside reference | The maintenance system’s own id, set when it answers |
| Status | Draft, Open, Sent, In progress, Done, Cancelled |
| History | Every status change and note, with actor and time, in the journal |

| Status | Set by |
| --- | --- |
| Draft | An agent, or a person saving without sending |
| Open | A person with Work items; or the class policy when an occurrence is raised |
| Sent | The node, when the outside system confirmed receipt |
| In progress, Done, Cancelled | A person with Work items, or the outside system through the API under its grant |

### Companies

A company record says who does work on the site, so that a work item, a person and a destination can name the same one. The site summary needs it for times per company (owner decision of 2026-12-21, AIO-947); its shape is the design lead’s (2026-12-21, AIO-984). It arrives with work items at v0.9.

- **The record.** A `co_` entity in the site model (`kelva-model`), added or retired in a draft and a publish in the Authority change class (Administer access with a fresh sign-in, never an agent), like a role or a grant, because it decides what a reader sees. One record ships and cannot be retired: **Site staff**. The name is an operated record of its own, at most 256 bytes, cleaned as untrusted text and classed as personal, because a sole trader’s company name is a person’s name. Changing or erasing the name needs Administer access too. After an erasure the id and the times stay, and the workspace shows “removed company”.
- **Not a tenant.** A tenant holds space in the building; a company does work on it. They are different kinds of record with different readers, and an organisation that is both has two records with no link.
- **How a person maps to one.** A person marked as the site’s own is Site staff, always, and a person whose mark changes to outside party has none until one is set. A person from an outside party has one company or none. An application, a service and an agent with no sponsor have one or none; an agent with a sponsor has its sponsor’s. An outside work item destination has one or none, set where the destination is set. The node never guesses a company from a name, an email address or a role.
- **Who sets it.** It is an authority change (Administer access, with a fresh sign-in), with four limits, because an integrator can be both an Administrator and one of the companies being timed. “Owner administrator” and “owner-held” are as [configuration-identity.md](configuration-identity.md) defines them (“Outside parties and handover”): a site is owner-held from the first sign-in of an owner administrator, for good, so a lockout or a disable never loosens these limits.
  1. Nobody sets their own company (`access_own_company`). An outside Administrator cannot set it on an agent, application or service they made or sponsor either; an owner administrator can, and gains nothing by it.
  2. Only an owner administrator gives Site staff to an outside person, application, service or destination, for example to a facility manager whom a managing agent employs. Before the site is owner-held nobody can.
  3. Once the site is owner-held, an outside Administrator may give only their own company, and only to a subject that has none. Any other company, and any change of one already set, needs an owner administrator, so nobody reads a competitor’s times by joining a colleague to it. The same holds for the records: an outside Administrator may add a company, but renames, erases or retires only their own. Every refusal under rules 2 and 3 is `access_needs_owner_administrator`, before the site is owner-held as after; cases 165 to 172 of [settings-and-rights.md](settings-and-rights.md) hold them.
  4. Before the site is owner-held an outside Administrator may set any company but Site staff, so that a site can be set up. They may also make a new account marked as the site’s own, which counts as Site staff, so until then the node cannot prove who reads every company’s times. Both stand on the list of what an outside party made in the owner’s name, on the handover checklist and the Security page, until an owner administrator confirms or ends them. Ending a company takes it away and nothing else: the person, application, service or destination has none from the next read, so they read no company’s times, their access is unchanged, work items keep the company they have, and the audit trail names who ended it.
- **What a work item starts with.** The destination’s company; otherwise the assigned person’s; otherwise not set. A role has no company, so an item assigned to a role stays not set until a person takes it. A company a person chose by hand is never overwritten by a later assignment.
- **Changing it on a work item.** Whoever holds the Work items right ([settings-and-rights.md](settings-and-rights.md), “The rights register”), except a person whose own company is not Site staff. An outside system’s grant and an agent never change it. Each change is journaled with the company before and after, and who.
- **Retiring one.** People, destinations and work items that name it keep it, and it is offered on nothing new.

Tests the build owes: an outside party with no company; an owner’s person given an outside company, refused; an outside Administrator who sets their own company, sets the company of an application they made, gives a colleague Site staff before and after the site is owner-held, or, once it is, gives a colleague a competitor’s company or renames or erases another company’s record, each refused; the same acts while the only owner administrator is locked out or disabled, still refused; an owner administrator who gives Site staff to an outside person, allowed; an owner administrator who ends a company set before the site was owner-held, after which that person reads no company’s times, keeps their access, and the audit names who ended it; a person whose mark changes to outside party, who loses Site staff at the next read; a role that hands an item to a person; a contractor and an outside system that try to change the company, both refused; a retired company with an open work item; an erased name, and the same after a restore; a name holding markup.

### Where work items come from

- **An alarm row**: any person with Work items ([settings-and-rights.md](settings-and-rights.md)). At most one open work item per alarm; later occurrences link to it.
- **The class policy**: none, offered on the row, or opened automatically for priorities at or above a set level. The shipped classes offer and never open automatically.
- **A case**: its In work state, as accepted.
- **Any page**, from the operator’s day review (R5), a failed commissioning check, or a comfort call (O3).

A person opens, assigns and moves one in the work item sheet at v0.9 (AIO-944). A technician's own open items are listed on My visit ([operator-workspace.md](operator-workspace.md), “My visit”; AIO-945).

### What a work item does to alarms and cases

- On an alarm, Done shows “not yet proven” until the alarm is **proven normal** (the lifecycle section). It never ends or closes an occurrence.
- On a case raised from that case, Done from the outside system moves the case to Fix claimed when the system’s grant allows, as the fault note already lets a maintenance system claim a fix. The re-test then decides.
- A service principal cannot acknowledge an alarm: acknowledgement names a person.

### Webhooks to a maintenance system

- **Outbound** events are the stream’s event shape: work item created and changed, and, where the subscription asks, alarm raised, cleared and acknowledged and case events. Each carries a delivery id and signature (a shared secret, with a timestamp). The delivery id is unique for each destination, step, repeat and channel and cannot be guessed ([notifications-escalation.md](notifications-escalation.md)); the alarm, occurrence and transition ids travel beside it.
- **One outbox.** Integration events and people’s notices go through the one outbox machine the notifications note owns. Subscriptions to integration events are owned by the API note, set by an Administrator with a fresh sign-in, never by an agent.
- **Inbound** status comes through the API’s work item operation, under a service principal whose grant covers work items only, with an idempotency key so a retried call changes nothing twice. Keys are kept for 7 days, after which a replay is a new call. Each change is journaled with that principal as actor.

**Bounds.** The journal never shrinks, so stored text is capped: a work item title at 200 characters, a work item’s description and each alarm or work item note at 4 KB, a shift note at 4 KB, and at most 50 subjects per work item. A longer value is refused with a typed error.

No parts, labour, costs, planned maintenance or scheduling are built. Those belong to the maintenance system, and the node hands off to it.

## AI-off parity and audit

Every alarm workflow in this note runs with AI off; agents add proposals and prose on top and nothing underneath depends on them. Every act lands in the node’s one hash-chained journal, so the alarm history is also the audit record.

### AI-off parity

| With AI on, the agent offers | With AI off, the node offers |
| --- | --- |
| Groups of alarms that look like one event | Device and network roll-up, the upstream hop, the first-out and the grouped flood view |
| A likely cause in words | The “why” panel and the toolbox’s point trace, with their closed verdicts |
| A bulk acknowledgement to accept | Bulk acknowledge on a filtered selection of up to 50, never Critical |
| A paragraph above the handover sheet | The handover sheet and “since you were last here” |
| Fixes for the worst offenders | The monthly report, naming the likely fix per alarm |
| A drafted work item | The work item form, prefilled from the alarm or case |
| A proposed rule or upstream link | Template defaults and the “changed from template” view |

### What the journal holds

Each entry has the fields of the one envelope ([data-and-service-patterns.md](data-and-service-patterns.md), “One journal envelope”), among them the node’s time and whether its clock was trusted, the source’s time where there is one, the subject, the actor and the origin (local or routed). Its body holds the rest: the right used, the reason or note, a group id for bulk acts, and the values before and after for any change. The kinds below are written short; in the journal the name of the crate stands in front, as in `alarms.alarm.raised`.

| Entry kinds | Written when |
| --- | --- |
| `alarm.raised`, `alarm.cleared` (with its end cause), `alarm.occurrence_closed` | The lifecycle moves |
| `alarm.unknown_entered`, `alarm.unknown_left` | The input stops or starts being trustworthy |
| `alarm.acknowledged`, `alarm.owner_changed`, `alarm.note_added` | A person acts; an agent only adds notes |
| `alarm.shelved`, `alarm.unshelved`, `alarm.out_of_service`, `alarm.returned_to_service`, `alarm.suppressed`, `alarm.unsuppressed` | An overlay starts or ends |
| `alarm.flood_on`, `alarm.flood_off`, `alarm.chatter_on`, `alarm.chatter_off`, `alarm.stale` | The service marks a pattern |
| `alarm.rule_changed`, `alarm.test_started`, `alarm.test_ended` | A rule is edited or tested |
| `alarm.attached_to_case`, `alarm.detached_from_case` | A person links an alarm to a case |
| `alarm.handover_given`, `alarm.handover_taken` | A shift is handed over |
| `work_item.created`, `work_item.changed` | A work item is made or moves |

The actor is always one of: a named person, an agent (with its role and grant), a service principal, a node service, or “at the device, actor unknown” for mirrored acknowledgements.

### Audit views and export

- **Per alarm**: every occurrence with its acts, in order.
- **Per rule**: its change history, which is the management-of-change record ISA-18.2 asks for.
- **Per person and per agent**: what each acknowledged, shelved, changed and proposed.
- **Per handover**: the sheet, who gave it and who took it.

Anyone with Read audit reads all of these. Nothing is edited or deleted; a correction is a new note. Export is a filtered read as JSON lines or CSV, signed with the node signing pair ([certificates-and-keys.md](certificates-and-keys.md)) with the chain head from v0.11.2 Harden, as the node lifecycle note set. Before then (from the audit reader at v0.8.1 Operate, AIO-523) the export is the same read, unsigned, and says so in the file and on screen; nothing is pruned until the signed export exists (design lead, 2026-12-21). There is no retention cap. The design keeps 21 CFR Part 11 in view without a claim: an acknowledgement is a record of who saw what, not an electronic signature.

## The seam with notifications and escalation

Agreed on 2026-12-19 with the sibling note, [notifications and escalation](notifications-escalation.md): this note decides what happened, and the notifications note decides who is told, how and when. Acknowledgement is the one fact a person gives that stops escalation; the end causes below are the facts the service gives.

| This note owns | The notifications note owns |
| --- | --- |
| The alarm record, its states and what counts as a transition | Routes, escalation steps and their timers |
| Acknowledgement, ownership, shelving, suppression and out of service, with their rights | On-call rotas; routing by place, equipment, priority and role |
| The class’s acknowledgement policy and response | Channels, site and personal quiet hours |
| Deciding a flood or chatter is on | The flood digest and the morning brief’s delivery |
| The attention list, the handover sheet, work items | The one outbox for people’s notices and integration events, receipts, retries and the delivery audit |
| What acknowledge, note, pass to and take over mean | The deep link and sign-in that reach them from a message |
| The end cause on every end, and which causes are a recovery | What each end cause sends, and the route override that sends alarms of equipment in commissioning to the job’s team |

### How it works

1. A class names a route by id. Routes, rotas and quiet hours are notification objects.
2. The notification planner reads the journal by sequence number with a durable cursor, and writes its outbox rows and its cursor in one transaction. Nothing is lost across a restart, and fault cases, proposals, overrides and node conditions use the same machine.
3. Only alarms escalate. Every other notice is a subscription without escalation.
4. Escalation of an occurrence stops on any of: acknowledgement; the occurrence ending as “returned to normal” or “mirrored normal”, for High, Medium and Low, and only these two send “cleared”; any other end cause (rule changed, rule removed, suppressed, cleared by owner) stops escalation with the message “ended: cause, by X”, never “cleared”. A Critical that returns to normal keeps escalating until acknowledged; a Critical ended by any other cause stops with “ended: cause, by X”, since only a person holding the Shelve Critical right can bring that about; shelved, suppressed (except in commissioning, which keeps the job’s team route) or out of service; folded under a case, unless Critical; superseded by a new occurrence. Each is a journal entry this note writes.
5. Ownership changes never restart or pause escalation.
6. Integration subscriptions belong to the API note; their events still leave through the one outbox.

### What this changes in the accepted alarms note

The accepted note queued each notification “in the same transaction as the transition that caused it” (conflict K4). With the planner, the transition’s journal entry is durable in its own transaction and the planner turns it into outbox rows in the next; the guarantee that no notification is lost holds, and a delivery may start a moment later. The routes, channels, delivery and webhook safety sections of the accepted note move to the notifications note, which keeps their decided content.

## Gaps and conflicts with accepted notes

Thirteen gaps are filled by this note, and nine conflicts are named; two of the conflicts go to the owner, and the rest are resolved here or left as defaults to watch. The accepted notes are amended by pull request once the owner accepts this one.

### Gaps

| Id | Gap in the accepted notes | Filled here by | Build issue it lands in |
| --- | --- | --- | --- |
| A1 | An occurrence ended by a rule edit, a suppression or a case snooze looked like a return to normal | End causes from a closed list; only true recoveries count as normal | AIO-81, AIO-102, AIO-923 |
| A2 | A flood had a start rule and no end rule | Ends after a 10-minute window with fewer than 5 new alarms; flood summary | AIO-102 |
| A3 | Chattering had no end | Ends after 60 minutes with no new occurrence | AIO-102 |
| A4 | An acknowledged alarm had no owner after the acknowledging person left | Owner on the occurrence; pass to and take over; flag after 12 hours | AIO-93, new handover issue |
| A5 | How a case row’s acknowledge relates to the case | Acknowledge means seen and leaves the case as it is (K8); an “Acknowledge and take” button records two separate acts | AIO-100, AIO-78 |
| A6 | Nothing proved an alarm fixed when its enable condition was off during the repair | “Proven normal” display | AIO-81 |
| A7 | No way to test a rule or a route without touching equipment | Test value inside the alarm service; test occurrences outside metrics; test interval for Critical | New issue |
| A8 | Rules held no reason for their priority | Rationalisation fields; the site alarm philosophy page | AIO-81, AIO-93 |
| A9 | Who acknowledged at the device is unknown | Later: read BACnet audit logs where devices keep them | No issue yet |
| A10 | “The site picks one notifier per kind of event” had no shape | The notifier-per-kind table | AIO-92, AIO-93 |
| A11 | The monthly report had six measures and no targets | Ten standard measures with targets, six Kelva measures, the counting rules | AIO-923 |
| A12 | Work items had a name and no record | The record, its statuses, inbound updates with an idempotency key | New issue |
| A13 | A failed sensor taken out of use could silence a Critical rule unnoticed | “Critical alarm not watching” on the Now page daily | O1 maintenance issue |

### Conflicts

| Id | Between | Conflict | Resolution |
| --- | --- | --- | --- |
| K1 | Alarms note (AIO-10) and the operator’s day review (O1) | AIO-10: a unit under maintenance suppresses only Medium and Low, and Critical alarms are suppressed only by the enable condition, bad data or device down. O1: “its alarms go to the visible suppressed count” | Decided by the owner on 2026-12-19: Critical alarms stay live during maintenance unless a person with the Shelve Critical right names them |
| K2 | Alarms note and common practice | Chatter is three occurrences in 10 minutes here; process plants commonly use three in one minute | Keep 10 minutes for buildings; a site setting |
| K3 | Fault note (agent triage of severity 3 and 4 cases) and alarms note (agents never acknowledge) | An agent’s case acknowledgement or snooze would act on a posted alarm | Owner question 2 |
| K4 | Alarms note and the notifications seam | Notifications queued in the transition’s transaction vs a planner reading the journal | Agreed with the notifications note: planner with a durable cursor |
| K5 | Alarms note (group by device during a flood) and the workspace note (one fixed order) | The flood view reorders the list | The grouped view is on by default during a flood, the plain order one step away, and both say which is shown |
| K6 | Commissioning note and alarms note | “Out of service, routed to the job’s team” contradicts out of service sending nothing | “In commissioning” is its own suppression cause |
| K7 | Alarms note’s band table and a vendor’s suggested ranges | Trouble (96 to 127) lands in High | Default kept; the report shows the band’s volume so a site can move it |
| K8 | Alarms note (“Acknowledging that alarm means seen. It does not assign, accept or close the case.”) and fault note (“Acknowledging that alarm means seen. It does not assign or close the case.”), against this note’s first draft, which made acknowledging a case row one act that also moved the case | One act would change escalation by time and span two services that share no transaction | Decided by the owner on 2026-12-20: the accepted rule stands; “Acknowledge and take” is two separate acts |
| K9 | Alarms note (“Critical alarms are suppressed only by the first three causes”) and this note’s table | Taken out of use and out of service include Critical; in commissioning routes Critical to the job’s team | This table supersedes the sentence; the alarms note is amended with the others |

## Cases the tests must cover

- A rule edit ends an occurrence as “rule changed”: not counted as a recovery, and no “cleared” is sent.
- An edit that would end an active Critical occurrence without the Shelve Critical right is refused with its reason; so are a delete, a revert, an algorithm change, a bulk or template edit and a publish that would orphan the rule.
- A Critical ended by a rule edit by a person with the right stops escalating and sends “ended: rule changed, by X”; a Critical that returns to normal keeps escalating until acknowledged.
- Maintenance on a unit leaves its High alarms and any Critical alarm it does not name live.
- An alarm acknowledged at the device shows “owner unknown” at the 12-hour flag.
- A mirrored device goes down with open occurrences: they stay open, marked unknown, and none ends.
- An acknowledgement for a superseded or closed occurrence changes nothing and says why.
- Two take-overs of one occurrence at once: one wins, the other is refused, and the journal holds one move.
- A hand-over repeated after a restart moves nothing twice.
- A flood ends only after a quiet 10-minute window, and a clock step does not end it early.
- Chatter ends after 60 minutes with no new occurrence.
- “Proven normal” is not shown while the enable condition is off.
- A test occurrence changes none of the live alarm’s facts and is left out of flood counts and metrics; a test is refused while the real alarm is active.
- A bulk accept of an agent proposal is refused when it holds a Critical row, holds more than 50 rows, or has expired.
- A work item update replayed with the same idempotency key changes nothing.
- A partial mirrored sweep: page 1 answers and page 2 times out, and nothing ends. On the alarm-summary fallback, an object back to normal but unacknowledged is not ended.
- On a case row, Acknowledge leaves the case New; “Acknowledge and take” with the case write failing leaves the alarm acknowledged and the case New, and says so.
- Stored text over its cap is refused with a typed error.

## Owner decisions

Three questions change what the product does, so each went to the owner as one card with a recommendation, in this order; two more followed the build lead’s review on 2026-12-20. Everything else in this note is a proposal the owner accepts or amends with the note as a whole.

| # | Question | Recommendation | Status | Answer |
| --- | --- | --- | --- | --- |
| 1 | Should putting a unit in maintenance also silence its Critical alarms? | No by default. The dialog lists the unit’s Critical rules; a person with the Shelve Critical right may include named ones, and each included one shows on the Now page until the mark ends | Decided | Decided 2026-12-19: no, unless named, as recommended |
| 2 | Should agents triage alarms beyond proposals, as they may for cases of severity 3 and 4? | No. Keep the decision that agents never acknowledge or shelve; they propose bulk acts a person accepts in one step. An agent triages a case only while it holds no posted alarm | Decided | Decided 2026-12-19: proposals only, as recommended |
| 3 | At a site with a BMS, which system notifies people about mirrored controller alarms? | The BMS by default: the node shows and counts them and sends nothing. The node notifies for its own rules, conditions and cases. A site setting per kind of alarm | Decided | Decided 2026-12-19, not as recommended: the node notifies for mirrored controller alarms too; a site setting per kind can hand them to the BMS |
| 4 | Should acknowledging an alarm also claim its fault case? | No: keep the accepted rule; offer “Acknowledge and take” as two acts | Decided | Decided 2026-12-20, as recommended |
| 5 | Should editing a limit that ends an active Critical alarm need the Shelve Critical right? | Yes, the same right as shelving it | Decided | Decided 2026-12-20, as recommended |

## Follow-up issues and what was checked

Most of this note lands in alarm issues already cut from the accepted note; four new issues are proposed. The issues were cut when the owner accepted the note.

### Existing issues that gain acceptance criteria

| Issue | Gains |
| --- | --- |
| AIO-79 journal | The alarm and work item entry kinds above, with group id and clock-trust flag |
| AIO-81 record and five algorithms | End causes (A1), proven normal (A6), rationalisation fields (A8), the Shelve Critical right on an edit that ends an active Critical occurrence |
| AIO-92 mirrored BACnet | Only a complete sweep ends a mirrored occurrence; the property-by-property mapping, event enrollment subjects, life safety band rules, the notifier-per-kind setting (A10) |
| AIO-93 classes, acknowledgement, operations | Owner, pass to and take over (A4); the full class fields; the site alarm philosophy page (A8) |
| AIO-95 workspace alarm list (v0.5 Watch) | Owner column, end cause in the detail |
| AIO-987 attention list during a flood (v0.9 Notify, with AIO-102) | Flood grouped view and first-out (K5) |
| AIO-97 shelving and suppression (v0.7.1 Commission) | The eight causes and two overlays; “in commissioning” as its own cause (K6); Critical alarms stay live during maintenance unless named by a person with the Shelve Critical right (owner, 2026-12-19) (K1) |
| AIO-98 routes and delivery | Moves to the notifications note’s issues; keeps the class’s route id |
| AIO-100 attention list across cases | Acknowledge on a case row acknowledges the alarm only; “Acknowledge and take” as two acts (A5, K8) |
| AIO-102 chatter, flood, stale (v0.9 Notify) | End rules (A2, A3) |
| AIO-923 monthly alarm report (v0.9 Notify) | The metric set and counting rules (A11) |
| AIO-103 agent access | Bounds, proposal expiry, pace, the answer to owner question 2 (K3) |
| AIO-986 publish and alarm rules (v0.5 Watch) | Orphaned rules named before a publish; the Shelve Critical right on a publish that ends an active Critical occurrence |
| AIO-117 rules on templates (v0.10 Sequences) | Bulk edit plan, “changed from template” view |

### New issues proposed

| Issue | Project | Milestone |
| --- | --- | --- |
| Shift handover sheet and the handover act, with ownership moves | Site services, with a Web workspace child | v0.9 Notify (AIO-439, AIO-440) |
| Rule test with a test value, test occurrences outside metrics, test interval for Critical rules (A7); its screen is part of the rule editor (AIO-488) | Site services | v0.9 Notify (AIO-441) |
| Work item record, statuses and the work item API with idempotent inbound updates (A12) | Site services, with an API and agents child | v0.9 Notify (AIO-442, AIO-443) |
| Read who acknowledged at the device from BACnet audit logs (A9) | Kelva drivers | None (after the first release) |

Accepted notes to amend by pull request after acceptance: alarms and events (lifecycle, suppression table and the Critical sentence of K9, routing sections pointing to the notifications note, and the rule-edit rights sentence, “operators may change limits, delays and deadbands”, which gains the Shelve Critical right on an edit that ends an active Critical), engineering and commissioning (the commissioning cause), fault detection (agent triage while a case holds an alarm), operator workspace (owner column, handover on the Now page).

### What was checked and what was not

**Read on 2026-12-19:** the accepted notes in the kelva repository’s `docs/design/` at `development` commit `bbfca3e`; the operator’s day handoff for the O1 marks; rusty-bacnet at `f7b6df9` (unchanged since the accepted note): the client’s event information, alarm summary, event notification receiver and acknowledge calls, the operations layer’s two alarm reads, and the Clause 21 audit notification and audit log query calls. Web sources are cited where used.

**Not checked:**

- The texts of ISA-18.2, IEC 62682, EEMUA 191 and the BACnet standard. Metric figures come from a vendor article quoting them; the priority ranges from a vendor’s help page.
- Whether any field controller or BMS reports acknowledgements in a BACnet audit log.
- The Haystack 4 documentation itself, beyond the forum threads.
- Any figure on a real site: every threshold, delay and target here is a proposal.
- Whether the library has added routine alarm outputs since OCL-278 was filed.

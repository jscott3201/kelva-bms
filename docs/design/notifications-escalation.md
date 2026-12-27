# Kelva notifications and escalation (AIO-426)

Exported on 2026-12-20 from the note accepted on 2026-12-19 (AIO-426). This file is now the source: amend it by pull request.

Accepted by the owner on 2026-12-19. Four of the six owner questions are answered; question 2 (reply codes) was deferred and is open, and question 6 (class quiet hours and High alarms) followed the build lead’s review and is open.

**Since acceptance.** Personal quiet hours are stored as the person's own Boolean schedule with no targets, evaluated by the schedule service and edited in its week editor (owner decision, 2026-12-20; [schedules-calendars.md](schedules-calendars.md), “Time across the node”). Question 2 (reply codes) stays open and is to be asked again before v0.9 Notify, when rotas are built. Milestones were renamed on 2026-12-20: all of notification lands in v0.9 Notify, rotas, web push and the morning brief included; “v0.4” in the owner answers below is the old name. Amended after the build lead’s review on 2026-12-20: a delivery id is unique per recipient, step, repeat and channel and cannot be guessed; only returned to normal and mirrored normal send “cleared”; in commissioning keeps notifying the job’s team; notification is a module of `kelva-alarms`; timers wait on the monotonic clock; the outbox has a cap and drops lowest priority first; every route ends in a role of last resort; each build issue carries its own test rows. [alarms-events.md](alarms-events.md) still describes routes and delivery as first written; where it differs from this note, this note is the later one and wins.

**Amended on 2026-12-21 (owner, AIO-948).** From v0.9 Notify a person may subscribe to the monthly site summary by email (“The monthly site summary”).

**Amended on 2026-12-21 (owner, AIO-971).** From v0.9 Notify a change in who can control the building is told to the people who look after access (“Security notices”). The recipients, folding rule and timing there are design-lead calls.

**Amended by [assistant-and-operator.md](assistant-and-operator.md) (AIO-1253, owner, 2026-12-24).** From v0.11 Agents the node may send a message for the assistant between a person's two set times, for one of four reasons and within a daily limit, and there is an end of day brief beside the morning brief.

**Amended on 2026-12-24 (owner, AIO-157).** From v0.11 Agents an agent may turn on a notice for the person it works for, once that person has allowed it (“What a person sets”, “Agents”).

Kelva tells the right person about an alarm on the node alone, with no cloud service, and keeps telling more people until someone acknowledges it in a signed-in session. This note designs who is told, how, when, and what is recorded. It extends the accepted alarms and events note (AIO-10), whose routes, queues, email and webhook it keeps.

## Summary

- **The workspace is the truth; every other channel is a copy.** A message never carries a credential and never changes an alarm on its own.
- **Only alarms escalate.** Every other notice (work items, proposals, overrides ending, demand events) is a subscription that is told once, or folded into a digest.
- **Routes resolve people, not addresses.** A step names a person, a role, an on-call rota or “responsible for this place”, filtered by place, equipment class and priority. The node works out who that is at the moment the step runs.
- **On-call rotas are built in**, with handoffs, cover and a warning when a rota will be empty. A paging service is still reachable by webhook.
- **Channels:** workspace, web push, email, signed webhook and work item. SMS, voice, chat and paging reach people through a service the site already runs, by webhook. All outbound traffic goes through the node’s one egress guard.
- **Acknowledging needs a session.** A link opens the alarm page; the person signs in by the site’s rules (a second factor for every remote sign-in). Reply codes, which would pause escalation where nobody can reach the node from outside, are not built while owner question 2 is open.
- **Fails toward telling people.** Quiet hours, personal preferences and empty rotas can move a message to a digest or the next step, never drop it. Every route ends in a role of last resort, and an alarm that reached nobody raises a Node alarm. A dead node is caught by the heartbeat.
- **Each person reads their own language, units and time format,** from site defaults and personal overrides. The first release ships English, through catalogues.
- **Everything is journaled:** who was told, by which channel, with what result, who opened it and who acknowledged. Agents read and propose; they never send, mute or acknowledge. One may add a notice to the list of the person it works for, where that person has allowed it.

## Scope and what is already settled

This note covers notification in feature set FS-12 and the morning brief of story S14. It is design only. Hosted relays and paid services are outside it: every part here works on one site node with no cloud.

### Settled elsewhere, kept as is

| Settled | Where | What it means here |
| --- | --- | --- |
| A class holds a route of ordered steps; later steps run after a delay while unacknowledged | Alarm note, AIO-98 | Kept. Routes gain recipient kinds and filters |
| Per-destination durable queue, at-least-once, backoff 10 s to 15 min, undelivered after 24 h | Alarm note, AIO-98 | Kept as the delivery rules of the one outbox. The delivery id changes: it is unique per recipient, step, repeat and channel, and random, so it cannot be guessed (amended 2026-12-20, with the alarm handling note) |
| One outbox for every push delivery, bounded, signed, failures visible, health as points | AIO-316 | The notification channels are destinations of that outbox |
| Quiet hours by a schedule or calendar; a bad schedule value means quiet hours do not apply; Critical ignores quiet hours | Alarm note, schedules note | Kept, and extended to personal quiet hours |
| No acknowledgement by email reply; no user template language | Alarm note | Kept. Reply codes are not built while owner question 2 is open; if one ever is, it pauses and never acknowledges |
| Agents may not acknowledge, shelve, change routes or send a notification on their own | Alarm note, decided | Kept, and extended to rotas and preferences, but for a notice that an agent adds for the person it works for (owner, 2026-12-24) |
| A second factor is required for Administrator, Engineer and every remote sign-in | Threat model note, owner decision 2026-12-19 | Acknowledging from a phone off site therefore needs a second factor |
| One egress guard: resolve and pin the address per connect, refuse private ranges unless allowed, no redirects, strip line breaks from mail headers | Threat model note F6, owner decision 2026-12-19 | Every channel goes through it |
| “Since you were last here” is the AI-off twin of the morning brief | Operator workspace note | This note adds its delivery outside the workspace |
| Units: site default plus personal override. Locale, clock format and week start: site setting plus personal override. English only, through catalogues | Operator workspace and units, locale and time notes | Messages are rendered per recipient with these |
| The node holds as little personal data as it can; audit is readable by anyone with Read audit and the person themself | Node lifecycle and security note | Contact details are kept apart from delivery records |
| No product names where a general term will do | Owner, 2026-12-19 | A paging or messaging service is named by kind, never by product |

### What this note changes

The alarm note said on-call rotas would not be built in the first release. They are now built in, at v0.9 Notify (owner question 1, decided for the milestone then called v0.4). SMS, voice, chat and paging stay behind a webhook, as the alarm note said (owner question 3, decided); web push is the one new channel the node sends itself. It also moves the emailed morning brief from “Next” into v0.9 Notify (owner question 5).

### The seam with alarm handling

The sibling note on alarm handling ([alarm-handling.md](alarm-handling.md)) owns the alarm record: states, transitions, acknowledgement, shelving, suppression, out of service and their rights, chatter and flood detection, the attention list and work items. This note owns what happens once a notifiable entry is in the journal: who is told, how, when, and the record of it.

1. A class names a route by id. Routes, rotas, quiet hours and preferences are notification objects.
2. The notification planner reads the node journal by sequence number with a durable cursor, and writes its outbox rows and its cursor in one transaction. Nothing is lost across a restart, which is the guarantee “queued with the transition” gave, and fault cases, proposals and node conditions use the same machine.
3. Escalation stops on acknowledgement, read from the journal.
4. Acknowledging from a notification is the alarm service’s acknowledge operation, reached through a link and a session. This note owns the link and the sign-in; the alarm note owns what acknowledge means.

Agreed with the alarm handling note on 2026-12-19. It adds: no “responding” state, since acknowledgement already names the person who owns the response; an occurrence owner, set by acknowledge and moved by “pass to” or “take over” (entry \`alarm.owner\_changed\`), which never touches escalation; and published facts this note routes on: \`alarm.flood\_on\` and \`flood\_off\`, \`chatter\_on\` and \`chatter\_off\`, presentation changes, and case attach and detach. In commissioning is a suppression cause that keeps notifying the job’s team only, through a route override keyed by that mark, which this note owns, and the stop rules below exempt it. In maintenance means no notices for the alarms it quiets; High alarms are never quieted by maintenance, and a Critical alarm the maintenance window does not name still notifies. The end of an occurrence is carried on `alarm.cleared` with its cause, and only returned to normal and mirrored normal send “cleared”. Phone actions match alarm handling: acknowledge, add a note, pass to and take over. Work items belong to alarm handling; sending one to a maintenance system is an integration event through the same outbox, with integration subscriptions owned by the API note.

The node is the default notifier for every kind of alarm, mirrored controller alarms included, because a site may have no other supervisory system (owner decision on the alarm handling note, 2026-12-19). A site may set a kind of alarm to “the BMS notifies”; alarm handling then marks those occurrences in the journal, and the planner sends nothing for them.

## Who gets told

A route step names who, and the node resolves that to people at the moment the step runs, so a handoff at 18:00 changes who is told without editing any route.

### Recipient kinds

| Recipient | Resolves to | Example |
| --- | --- | --- |
| Person | That person | The chief engineer |
| Role | Everyone holding one of the node's roles, optionally only those responsible for the place | Every Operator |
| Responsible for the place | People named responsible for the alarm’s place, found by walking up the place tree from the point to equipment, space, floor, building and site; the nearest level that names someone wins | Building B’s technician, else whoever the site names at site level |
| On-call rota | Whoever is on call in that rota now, with cover applied | Mechanical on-call |
| Destination | A webhook, an email list, a paging or messaging service | The maintenance system’s inbox |

“Responsible for” is a new assignment of a person to a place, with an optional system kind (HVAC, lighting, metering). It is site data, edited live and journaled, and it grants no rights: it only steers messages. It is an ask of the site model and identity notes (gap N1).

### Routing filters

Each step may narrow what it takes, on top of the class: a place (a building, floor or zone and everything under it), an equipment class or a single piece of equipment, a minimum priority, and which transitions (to active, back to normal, acknowledged, escalated). A site with two buildings and two teams keeps one Equipment class and writes two steps, one per building, instead of two classes.

### On-call rotas

A rota is an ordered list of people and a handoff rule. The first release offers two rules: rotate at a fixed day and time each week, or follow a named Boolean schedule from the schedules service, with one list for “on” and one for “off” (day staff and night staff).

- **Cover.** A person may take another’s turn for a stated time; a supervisor may assign it. Cover is journaled and shown on the rota.
- **Look ahead.** The node checks the next 7 days at every change and once a day. A gap where nobody is on call raises a Medium Node alarm naming the gap, days before it happens.
- **Empty at run time.** If a rota resolves to nobody, its step is skipped at once and the next step runs, with the reason in the journal.
- **Who is on call now** is one read operation and a line on the Now page. Times are handoffs in the site’s zone, so a daylight saving change moves the hour with the clock, as the schedules note requires.
- **Not in the first release:** layered rotas, follow-the-sun across zones, and shift trading by request and approval. A site that needs them keeps its paging service behind a webhook.

### Escalation chains

A class’s route is the chain. Each step has a delay from the occurrence start, and runs if the occurrence is still unacknowledged when the delay ends.

| Part | Rule |
| --- | --- |
| Delay | Minutes from the start of the occurrence. Step one is usually 0 |
| Reminder | A step may repeat to the same people every N minutes until the next step, at most 3 times. Proposed default: Critical repeats every 5 minutes, others do not |
| Last step | May repeat every N minutes until acknowledged, with no limit. The default route for Critical does; others stop |
| Stops on | Acknowledgement, which also sets the occurrence’s owner. Any end of the occurrence before acknowledgement stops it for High, Medium and Low. A Critical that returns to normal runs on until acknowledged; a Critical ended by any other cause stops, since only a person holding the Shelve Critical right can bring that about (the same rule as the alarm handling note). Shelving, suppression (except in commissioning, which reroutes), out of service, folding under a case (unless Critical) and a superseded occurrence also stop it. Passing ownership never restarts or pauses it |
| End message | When an occurrence ends, everyone already told gets one message. It says “cleared” only when the cause is returned to normal or mirrored normal; any other cause, cleared by owner included, sends “ended: <cause>, by <who>”, such as a rule edited or removed. Out of service is an overlay, not an end cause: it stops the chain with “out of service, by <who>” |
| Rule changed | If the change ends the occurrence, as above. If the occurrence stays active, its chain keeps its start time and follows the class’s route as it now stands; steps already run are not repeated |
| Shelved or suppressed | Pending steps and reminders are cancelled; nothing more is sent until the alarm returns, and a new occurrence starts its route from step one. Suppression by commissioning is the exception: it reroutes to the job’s team |
| Everyone skipped | If every recipient of a step is in quiet hours, muted or not on call, the step counts as run with nobody told, and the next step runs at once. A step that reaches nobody never holds the chain |
| Last resort | For High and Critical only, every route ends in a role of last resort, Administrator unless the site sets another. If the last step reaches nobody, not even by a digest, that role is told regardless of quiet hours and mutes; if that too reaches nobody, the node raises a High Node alarm “alarm reached nobody” in the workspace, on every open session. A Medium or Low alarm held for a digest has reached someone, and wakes nobody |

*Diagram: Escalation runs until a person acknowledges (escalation chain · one loop per step)*

Each step resolves its people afresh, so a rota handoff between steps changes who is told next. Only acknowledgement, or one of the stop events above, ends the loop; a Critical alarm does not stop on clear.

The proposed default route for the Equipment class stays as the alarm note set it: the Operator role at once, the people responsible for the place after 15 minutes (the site level names the facility manager), the after-hours destination after 60. The node's built-in roles are in [settings-and-rights.md](settings-and-rights.md); “facility manager” is a persona and here the person named responsible for the site, not a role. This note adds a default Critical route that starts with the on-call rota and the Operator role together, reminds every 5 minutes, and repeats its last step until acknowledged.

Running timers wait on the monotonic clock, and the clock port decides when a step is due (pattern 14 of the data and service patterns note). Wall time is stored only so a due time survives a restart. The boot clock runs through a suspend but does not count a hypervisor pause, so on any possible or confirmed lost time the planner checks every pending step against wall time and runs the due ones at once.

After a restart nothing is known to have ended until the first evaluation (pattern 13, start knows nothing). An overdue step for an occurrence found still active runs at once, coalesced into one message per person; an occurrence that the first evaluation finds ended sends its end message instead of its overdue steps; a Critical step runs at once without waiting. A long outage is downtime or lost time of more than 15 minutes, the default delay of a second step; after one, or a restore with automation stopped, each recipient gets one summary of what is open and nothing step by step. If the clock is not trusted, due times are measured from the boot clock and a step runs early rather than late.

When a commit’s outcome is not known (the store could not say whether it landed), the planner reads back whether its outbox rows and cursor exist before it writes again. Each outbox row carries a planning key made from the journal sequence number, step, repeat, recipient and channel, under a unique index, with the random delivery id stored beside it, so the read-back finds the row by its key, so a step is neither lost nor sent twice.

## Channels

Every channel is a destination of the one outbox, and every outbound connection goes through the egress guard. Only the workspace needs no network beyond the site.

| Channel | First release | How | Limits |
| --- | --- | --- | --- |
| Workspace | v0.5 Watch | The attention list, a counter in the header and a toast. A workstation may also turn on a sound for a new Critical alarm, off by default ([operator-workspace.md](operator-workspace.md), “New Critical alarms”). An office screen with nobody signed in is still to be designed (AIO-940, v0.9), its sound included | Truth. Needs a session |
| Web push | v0.9 Notify, off until a site turns it on | The browser’s own push service, with the node’s VAPID key pair and an encrypted payload, so the push service sees only an endpoint and a time. Rotating that key pair ends every browser subscription: the workspace asks each browser to register again when it is next opened, and email and other routes carry on meanwhile ([certificates-and-keys.md](certificates-and-keys.md)) | Needs egress to the browser makers’ push services. A phone must have the workspace installed to its home screen, and must trust the node’s certificate |
| Email | v0.9 Notify | The site’s mail relay over STARTTLS or TLS, plain text with a link | No acknowledgement by reply. No tracking pixel |
| Webhook | v0.9 Notify | HTTPS POST of the stream’s event shape, signed over body and timestamp | As the alarm note set |
| Paging or messaging service | v0.9 Notify | A webhook destination the site points at the service it already runs, which then sends SMS, calls or chat messages | That service owns its own delivery, replies and receipts |
| Work item | v0.9 Notify | A class may open a light work item | Owned by alarm handling |
| SMS, voice, chat sent by the node | No | Decided 2026-12-19: webhook only |  |

### Paging and messaging services

The node sends no SMS, voice call or chat message itself. A site that wants them points a webhook destination at the paging or messaging service it already runs, and that service reaches the phone. To let the service reach the right person:

- A person’s contact plan may name a webhook destination, set by an Administrator, beside their email and push devices.
- The webhook body names the recipient: their `us_` id and an external handle the site sets per person, such as their id in the paging service. A step that tells a role sends one body per person resolved.
- The body carries the full form for the service’s own use and a `short_text` field of at most 160 characters, which the service can send as one text message.
- The node does not read replies or delivery reports from the service. If the service has its own acknowledgement, it stays there; acknowledging in Kelva still needs a session.

### Message forms

| Form | Used by | Holds |
| --- | --- | --- |
| Full | Email, webhook, workspace | Priority, alarm name, place path, value and limit with units, since when, class, response steps, who else was told, link |
| Short | Web push, and the webhook’s short\_text field | Priority, site short name, equipment name, condition in a few words, link. Fits 160 characters, so a paging service can send it as one text message; names are cut, never the priority or link |
| Minimal | Any channel a site marks so | Priority, site short name, “1 new alarm”, link. No names leave the site |

**Names in every form** come from the site model, never from a device’s own text. Markup, web addresses and control characters are taken out, and each is cut to 80 characters, or shorter where the form is short. An alarm keeps the name of its unit whoever set it, because whoever gets it must know which unit it is. So an agent that may publish a rename can put up to 80 characters of its own into the next alarm message about that unit; a site that grants that right should know it ([assistant-and-operator.md](assistant-and-operator.md), “The name in it”, has the stricter rule for the assistant’s messages).

By default email and webhook carry the full form, and web push and the webhook’s short\_text field carry the short form; a site may switch any channel to minimal (owner question 4, decided 2026-12-19).

### On the phone

A notification opens `/alarms/<id>` in the installed workspace (the operator workspace note: phone is the same workspace, with no offline building data). The alarm page on a phone puts, top to bottom:

1. A priority band with the alarm name and the place path, and “active 12 min” or “cleared 3 min ago”.
2. The value against its limit, with units in the person’s units, and a 1-hour sparkline.
3. Who owns it, or “not acknowledged”, and who has been told so far, with the channel and result.
4. Actions as large buttons within a thumb’s reach: Acknowledge (with an optional note, required where the class says), Add a note, Pass to, Take over, and the response steps. Shelve and anything that commands equipment stay on the full page and follow their own rights.
5. The equipment’s “why” panel one tap away.

No action is taken by opening the link. Nothing on the lock screen beyond the short or minimal form.

## Acting from a notification, securely

A notification is a pointer, not a key: whoever holds the message learns that an alarm exists, and nothing more can be done with it. Acknowledging happens in a signed-in session under the same rules as at the desk.

### The link

- The link is the alarm’s stable address, `https://<node name>/alarms/al_…`, plus the delivery id as a query value. It carries no token, no session and nothing signed.
- After sign-in, the delivery id lets the node record “opened” against that delivery, for that person only. A delivery id that belongs to someone else is ignored, not an error.
- Opening the link takes no action. Acknowledge is a button press on the page, an Invoke on the named action, as the API note set.
- A forwarded email therefore gives the reader a link to a sign-in page, nothing more.
- Each delivery id is unique to one recipient, step, repeat and channel, and is 128 random bits from the node’s random source, so two people told of the same alarm hold different ids, a reminder carries a new one, and a made-up id records nothing.
- The page a link opens names one occurrence, and acknowledging there acknowledges only that occurrence, never another of the same alarm or a group.

### Sign-in from a phone

- A remote sign-in needs a second factor (threat model, question 1). “Remote” is the session origin the identity note defines, so a phone on the site’s Wi-Fi follows the site rule and a phone on a VPN from home follows the remote rule.
- An installed phone may keep a remembered session: proposed at 30 days, ended after 7 days unused, ended at once by the person or an Administrator from the sessions list. The second factor is proved at the start of that session, not on every acknowledge.
- Acknowledge, note and pass to need a valid session only. Shelving, out of service and any equipment command keep their own freshness rules.
- If the identity provider is down, the linked local credential works as the lifecycle note decided.

### When nobody can reach the node from outside

The node opens no inbound path to the internet, and the first release has no relay: the open relay a site can host itself comes with the site link after it ([site-link.md](site-link.md)). Until then, off site, a person reaches the workspace only if the site gives them a way in, such as its VPN. Where it does not, an on-call technician at home can be told but cannot acknowledge, so escalation would keep calling more people while the first one is already driving in.

A possible answer, owner question 2, was a reply code that pauses escalation for 30 minutes, never acknowledges, and reaches the node only by outbound polling. It was deferred on 2026-12-19, and with SMS, voice and chat behind a webhook (question 3) the node has no channel to poll for replies. In the first release, a person off site with no way in is told and drives in; a paging service with its own acknowledgement may stop its own calls, but not Kelva’s escalation. When question 2 returns, alarm handling’s rule that acknowledgement is the one fact that stops escalation needs an amendment to admit a pause.

### Through the egress guard

- The guard is a node-level port that `kelva-node` builds and injects into the notification module at construction (threat model F6); the module holds no HTTP or mail client of its own.
- Every channel resolves and pins the address at each connect, refuses private ranges unless allowed, follows no redirect and caps the response.
- Mail headers are built from fixed fields with line breaks stripped. Names from the site model appear in the body, never in a header other than the subject, which is cut to 120 characters and cleaned.
- The exposure statement lists every outbound host that notification may use: the mail relay, each webhook destination’s host and the browser push services if web push is on.
- Only the administration right adds or changes a destination, a profile or a secret, with a fresh sign-in, as the API note set for webhooks.

### Contact details

- A person’s email address or push device is used only after a test message with a code proves it. This stops a typing error from sending alarms to a stranger, and stops one person from sending another’s alarms to a number they own.
- Verification sends are limited to 5 a day per person, so the preferences page cannot be used to flood someone’s inbox.
- An Administrator may enter and verify contact details for a person with no account of their own, such as a contractor on a rota.

## Quiet hours, digests and the morning brief

Quiet hours and digests decide when a person is told, never whether someone is told.

### Two kinds of quiet hours

| Kind | Set by | Applies to | Never holds back |
| --- | --- | --- | --- |
| Class quiet hours | Engineer alarms right, on the class, by a schedule or calendar | Every recipient of that class’s steps | Critical; any step when the schedule’s value is not good |
| Personal quiet hours | The person, as a weekly time range in the site’s zone | That person only | Critical while the person is on call; any step where the person is the only one left to tell |

What quiet hours hold back goes into that person’s next digest. If quiet hours would leave a step with nobody to tell, the step falls through to the next one, as under escalation.

Open for the owner (question 6): class quiet hours can hold a High alarm for a whole night. The proposal keeps that, since the class author chose it and the route’s last resort still applies.

### Digests

| Digest | When | Holds |
| --- | --- | --- |
| Held | At the end of the person’s or the class’s quiet hours | What quiet hours held back, grouped by place, then priority |
| Flood | While alarm handling has `alarm.flood_on`, every 10 minutes per recipient | New, cleared and still active counts by equipment, the five newest, and a link to the grouped list. Critical still goes out singly |
| Rate | When a recipient passes 10 messages in 10 minutes | As flood, for that recipient only. Critical never goes into a rate digest |
| Subscription | Daily or weekly, at the person’s chosen time | Notices from subscriptions (below) set to digest |

A digest is one message with its own delivery id, listing the delivery ids it replaces, so a receiver that deduplicates can still match each item. A digest body lists at most 50 items, then a count of the rest and a link.

On `alarm.flood_off` the last flood digest goes out at once with the final counts, and single messages resume. On `alarm.chatter_on` the occurrence stops sending a message per transition and its recipients get one “chattering” notice; on `chatter_off` one notice says it settled, with the count of transitions.

### Subscriptions, for everything that is not an alarm

Only alarms escalate. Every other notice is something a person subscribes to, told once, or folded into a digest:

| Notice | Default for whom |
| --- | --- |
| A work item assigned to me | The assignee, at once |
| An alarm passed to me | The new owner, at once, by their alarm channels |
| An occurrence I own reaches alarm handling’s 12-hour flag | The owner, at once |
| A proposal waiting for my approval | People with the right to approve it, in the daily digest |
| An override, lease or out-of-service period I set ends in the next 24 hours or passed its review date | The person who set it, at once |
| A demand event announced or changed | The Operator role, and whoever is responsible for metering at the site, at once |
| A comfort call follow-up due | Its owner, in the daily digest |
| A place or equipment I follow changes condition | Nobody by default; any person can follow any place |
| The monthly site summary | Nobody. Email only, and only the person can turn it on (“The monthly site summary” below) |
| An update waiting, a backup made or failed | Administrators, in the daily digest (a failed backup is also a Node alarm) |
| A change in who can control the building | “Security notices” below, at once |

A site may change these defaults per role, and a person their own, to any channel or to off. Security notices are outside both and follow their own rules below. The monthly site summary follows its own rules instead.

### Security notices

Decided 2026-12-21 (owner, AIO-971). The audit trail records a lockout or a new Administrator, and nobody reads it at the time. These changes are told within minutes. A security notice is never an alarm: it raises no occurrence, pages nobody and does not escalate.

An **access role** below is the Administrator role, or any role that holds Administer access, End access or End outside access. **By any road** means a grant, a disable, a publish, an import, a restore, a provider group row, an end date that passes, or an update, an automatic return or a rollback that changes what a built-in role holds.

| Kind | What happened | From |
| --- | --- | --- |
| Lockout | An account is locked after failed sign-ins | v0.9 |
| Lockout of an access role | The same, for somebody who holds an access role | v0.9 |
| Access role given | Somebody gets an access role, or a role they hold becomes one, by any road | v0.9 |
| Access role taken away | Somebody loses an access role, by any road | v0.9 |
| Sign-in reset | The password or second factor of somebody who holds an access role is reset by another person | v0.9 |
| Address changed | The email address of somebody who gets security notices changes | v0.9 |
| Mark changed | A person's outside-party mark changes | v0.9 |
| Built-in role changed | An update changed what a built-in role may do with something the build before already had, or which right covers it. One notice names each role with what it gained and lost, and the flagged grants of outside parties that can do more ([configuration-identity.md](configuration-identity.md), “Built-in roles”). A node's first role table sends none. After a restore, an automatic return or a rollback the notice of the kind Restore has the difference, so none of this kind follows | v0.12 |
| Remote access opened | Standing remote access for outside parties is turned on ([remote-administration.md](remote-administration.md)) | v0.9 |
| Access ended | Other access is ended with End access or End outside access | v0.9 |
| Outside account | An outside party makes an account on an owner-held site ([settings-and-rights.md](settings-and-rights.md), “Ending access”) | v0.9 |
| Recovery at the box | A code from `kelva-node recover` is used, to make an administrator or to be vouched for ([configuration-identity.md](configuration-identity.md), “Losing the way in”) | v0.9 |
| Trust added | A trust anchor, a trusted key digest or a paired reader is added | v0.9 |
| Mail changed | The mail relay, its credential, or the egress allowance that lets the node reach it is added, changed or removed | v0.9 |
| Restore | A bundle is restored, on a clean box or over a store the node had, a build is rolled back, or a failed update returns to the build before | v0.9 |
| Security contact | The security contact is set, changed, confirmed or removed | v0.9 |
| Notices off | A person turns their own security notices off | v0.9 |
| Agent raised | An agent is given a level above Observe (AIO-157) | v0.11 |
| Provider changed | An identity provider (AIO-469) or a provider group row (AIO-953) is added, changed or removed, or an ended group role is given back | v0.17 |
| Provider account | An account is made through an outside party's provider on an owner-held site, or an account is linked to a provider or unlinked (AIO-469) | v0.17 |

A row that arrives after v0.9 is built and tested by the issue it names. A note that adds a new way into the node adds its row here.

- **Who is told.** Everyone with the Security administrator role who can be reached, or everyone with the Administrator role where none of them can, the person who made the change included. **Reached** means a verified address and security notices not turned off. The recipients are those who held the role before the change as well as after it, so whoever takes the role from the only Security administrator cannot do it unseen. A recovery at the box is told to every Administrator as well.
- **The owner's side hears.** On an owner-held site, where none of those people is both marked as the site's own and reached, the owner administrators are told too, those who turned their own notices off included, since here it is better to tell too many. So an integrator is never the only one who hears while somebody of the owner's side can be reached.
- **The security contact.** A site may add one mailbox, proved with a code like any other contact, so that the notice does not depend on one person's account. Setting it is an act of Administer access. It counts as the owner's side only once an owner administrator has set or confirmed it; one that an outside party set stands on the list to confirm. The mailbox has no role and may be read by several people, so its copy names nobody: it says the kind, the count, when, by which road, and whether the person who did it is of the site's own or an outside party. The full text is a choice of its own that the audit trail keeps. On an owner-held site only an owner administrator makes it (`access_needs_owner_administrator`), and a contact that no owner administrator has set or confirmed gets the nameless copy whatever was chosen before, one from before the site was owner-held included. Confirming it asks for the choice again, and so does any change of the address. After a restore the contact counts as confirmed only if it is the same one, confirmed, that this node had before. So a mailbox that an outside party set never receives the names of the owner's people, during their access or after it.
- **Turning it off is told.** These notices are not among a site's defaults for a role, so nobody with the Notifications settings can switch them off for others. A person may turn off their own only while somebody else, or the security contact, still gets them; on an owner-held site that has to be somebody of the owner's side, or a contact that counts as it. Otherwise it is refused. The act is itself a notice to those who remain. A changed address, of a person or of the contact, is told at the old one and the new one.
- **At once, by email only.** Quiet hours do not hold a security notice. It never goes to web push, a webhook or a paging service, and no contact plan sends it there.
- **A fixed form.** A security notice says what changed, who did it, from where (local or the remote road), when, and which page of Engineering mode shows it. A site that sets email to the minimal form does not shorten it. Its link opens that page after a sign-in. It never holds a password, a code, a token or a link that signs somebody in. Names in it are plain text, with markup and web addresses taken out, since whoever caused the notice may have chosen the name.
- **Folding.** A kind is one row of the table, and kinds never share a fold, so a flood of lockouts cannot hide a new Administrator or a locked one. The first notice of a kind goes at once and opens a window of 10 minutes. What else of that kind happens in the window becomes one summary at its end, with the count, who did them and the first 50 names; with nothing in it, no summary goes and the next one is a first notice again. For the kind Lockout alone, a window that had a summary is followed by one of an hour, and so on until an hour passes with none, which ends the flood. The planner stores each open window with its cursor, so a restart neither loses a summary nor sends it twice; a window whose end passed meanwhile closes at once, and a clock set back never makes one longer than its own length. The 10 minutes, the hour and the 50 names are fixed, not settings. A security notice does not count toward a person's rate digest and is never put in one.
- **A change to the mail itself.** Whoever moves or removes the relay could silence every later notice. So the notice of that change goes out through the relay as it stood before, its credential and allowance kept sealed for that one notice until it is accepted, 24 hours at most, and through the new relay as well. Everything else uses the new one at once. Where the old relay did not accept it, the notice counts as undelivered even if the new one did. What the operating system or the network does to the path is outside the node's sight; there the relay's own failure alarm is the sign.
- **After a restore, an automatic return or a rollback.** The step that replaces the store compares the old one with the new one: who holds an access role, the role tables, the marks, the mail relay, the security contact, the trust entries, standing remote access for outside parties with its flags, and the open access windows. The role tables have to be compared here, because the store that comes back has its own build's table as the newest and so writes no entry on it. It writes one notice of the kind Restore with every difference, every end that was carried over and each stop switch that was, by name ([node-updater.md](node-updater.md), “Ended access stays ended” and “A tripped stop switch stays tripped”), for the recipients of both stores, and carries over the security notices that the old store had not yet sent or not yet planned, folded by kind so that the list is bounded. They go out as a change to the mail does, through the old store's relay and the new one's. If the window fails and the node goes back to the old store, a notice may arrive twice with the same delivery id. Where the old store cannot be read, the notice says that nothing could be compared and that remote access is closed. On a clean box there is no old store, so the notice says only that the node was restored.
- **When it does not arrive.** The planner reads the change from the journal after it is stored, so a dead mail server never blocks the change, and the delivery id keeps a restart from planning it twice. In a full outbox it ranks with High. With no relay or nobody to reach, it is journaled as skipped. An undelivered or skipped notice is shown to each person it was for when they next sign in, until they have opened it, and stands on the Sessions and access windows page. That page, and from v0.11.2 the Security page, also says when security notices reach nobody, and, on an owner-held site, when they reach nobody of the owner's side.

### The morning brief

The morning brief is the Now page of the operator workspace note (its “needs you” list and its “since you were last here” summary), sent to a person at a time they choose instead of waiting for them to open the Now page.

- **AI off, always present.** The node builds it from the journal with no model: the Now page’s “needs you” list as it stands when the brief is built (alarms and cases, overrides ending or past review, node conditions), the “since you were last here” sections for what changed since the last brief, the shift note, and who is on call today. It is complete on its own.
- **AI on, a labelled paragraph above it.** If the site has an assistant, it may add a short paragraph marked as written by the assistant, which cites the rows below it. The node never asks for a paragraph at a person’s time. The watching agent writes one in its rounds before the site’s hours begin and end. A brief takes the newest one, with its time, if this reader may read every record that it cites. Otherwise it goes without. The brief is never held for a model. The paragraph is plain text: the node strips URLs and markup from it, so the only link in the brief is the node’s own, and field text it quotes stays untrusted.
- **Bookmark.** Sending the brief does not move the person’s “since you were last here” bookmark; only “Mark as seen” in the workspace does, as the workspace note decided.
- **Channel.** Email, in full form, by default. A short form by push says “3 new, 1 Critical” and links to the Now page.
- **Data leaving the site.** Writing the paragraph sends what the watching agent reads to whatever model endpoint the site configured, under the AI settings that already govern the assistant. With AI off nothing leaves the site but the email itself.

The brief is sent outside the workspace from v0.9 Notify, by email or push as each person chooses (owner question 5, decided 2026-12-19).

### The end of day brief and messages for the assistant

From v0.11 Agents (AIO-1255); the rules are in [assistant-and-operator.md](assistant-and-operator.md).

- **End of day brief.** Built and sent as the morning brief is, with AI on or off: what still needs somebody, what ends or falls due before the next morning, and who is on call tonight.
- **Messages for the assistant.** The node may send a person one message for a remark or a proposal of the watching agent, when the person has turned that on and the node has found one of the four reasons true. A supervised part of its own checks that, with its own cursor and a time limit: the planner of alarm notices reads no remark and waits for no such check. The node writes the text. It goes by push or email and never escalates, reminds or reaches a paging service or a webhook.
- **Behind every alarm.** In the outbox such a message ranks below all alarm notices, and it is not counted toward a person’s rate digest. Personal quiet hours hold it always, on call or not, and so do the hours that the person set for the assistant alone, which hold no alarm. A flood holds it until the flood is over. While the outbox is at its cap, none is written.
- **Its own sender.** No sender of alarm notices runs such a check, waits for one or has a row for the assistant before an alarm. The part that checks releases a row for one attempt, to a sender of its own for each destination.
- **Not retried for 24 hours.** The checks are repeated before every attempt, and the row ends at the time that the message names or at the person’s next set time, whichever comes first.

### The monthly site summary

The one scheduled report of the first release: email only, from v0.9, off until a person subscribes, written without AI (owner decision of 2026-12-21, AIO-948). Every other scheduled report stays with FS-16. It exists for people who will not sign in each month, first of all the owner. The rest of this section is the design lead’s, 2026-12-21.

**Who turns it on.** Only the person, for themselves. It is outside a site’s defaults per role and outside what an Administrator may set for someone else; an Administrator may only turn it off for them. A site switch, “Monthly site summary by email” in the Notifications settings group, stops it for everyone at once; it ships on, and turning it back on is a looser change. An agent or an application cannot subscribe.

**What is sent.** The closed month’s stored report, read for that person through the one function that filters it by place and company ([operator-workspace.md](operator-workspace.md), “The month as a record”). Nothing is built for the email.

| Who, and how the channel is set | What the message holds |
| --- | --- |
| A person of the owner’s side, email in full form | Plain text, complete on its own: the month’s sentence, each figure with its basis, fixed and verified, times per company, what was still open, and the link |
| Email marked minimal | The site’s short name, “The June 2026 summary is ready” and the link. No figure and no name leaves the site |
| A person of an outside party, however the channel is set | The minimal form. An email reaches them whether or not an access window is open, unless that grant has standing remote access, so the figures always wait for a sign-in |

**What it never holds.** The name of a person as the node knows them (an account, an assignee, whoever closed a case) or their contact details, a work item’s title, note or any other free text, text written by a model, an attachment, or a link other than the node’s own. Equipment, place, rule and company names are the site’s text: URLs, markup and control characters are stripped from them, and each is cut to 80 characters. A section lists at most 50 rows, then a count of the rest, and the whole message is at most 64 KiB: past that, sections end early and say so.

The full form does name companies, because times per company mean nothing without them, and a sole trader’s company name is a person’s name. So it goes only to the owner’s side; a site that does not want it to leave marks email minimal; and since an erasure cannot reach a message already sent, the page where a person turns the summary on says so.

**When.** The planner reads the journal entry `report.closed` and writes one due row per report, person and channel, a unique key. It is due on the 1st at the person’s Digest time (07:00 by default), or when the month closes if that is later; the skipped and repeated hour follow the housekeeping job rule (“A job catches up once”, [schedules-calendars.md](schedules-calendars.md)). Personal quiet hours move it to their end, on its own and not inside the held digest. If it goes more than 24 hours late it says so. After a long outage the due rows are written once every missed month is closed, and only for the newest; its text names the older months, which are in the workspace, and each is journaled “skipped, newer month”.

**How it travels.** When it is due, the node checks again that the person’s access stands, that the address is verified and that both switches are on, then writes one outbox row, which goes to the site’s mail relay through the egress guard like every other message.

- **Priority.** Below every alarm: one that waits for the same relay goes first. It is never folded into a digest and does not count toward the rate limit. While the outbox is at its cap the due row waits, so it takes no room from an alarm and is not dropped.
- **Once, with one honest exception.** One row is planned per person and month. If the node stops between the relay’s acceptance and the record of it, the message goes once more with the same delivery id. After a restore from a backup made before the send, the month may go again, and it says that the node was restored.
- **Retries.** For 7 days from the day it was due, instead of the usual 24 hours, because it is not urgent. Then it is marked undelivered.

| Failure | What happens |
| --- | --- |
| Mail relay down | It waits and is retried for up to 7 days. The failing destination raises its Node alarm as usual |
| No mail relay set up | The preference cannot be turned on, and says why. If the relay is removed later: journaled “skipped, no mail relay” |
| The address is removed, or was never verified | Journaled “skipped, no verified address”; a queued row is cancelled |
| Access ended, or the person may no longer read the site summary | Journaled “skipped, no access” |
| Undelivered after 7 days | The person sees it on their site summary: “The June email did not reach you” |

There is no fallback to another channel. The stored report stays readable in the workspace whatever happens to the email, and the message is not an alarm, so it never escalates.

## Delivery, receipts and what happens when things fail

Delivery keeps the alarm note’s rules and adds receipts, fallback between channels, and a clear account of each failure.

### How a notice travels

1. The planner reads the next notifiable journal entry by sequence number.
2. It finds the route (an alarm’s class, or the subscriptions for other notices) and the steps due now.
3. It resolves each step’s recipients at that moment: rotas, responsibility, roles.
4. It applies quiet hours, personal preferences and rate limits, and picks each person’s channels.
5. It renders one message per person and channel, in that person’s language and units.
6. It writes the outbox rows, the next due times and its cursor in one transaction. It reads at most 500 entries per pass and commits per batch, so its memory is bounded.
7. A sender per destination takes rows in order, through the egress guard, and records each attempt.

### Receipts

| Receipt | Means | Comes from |
| --- | --- | --- |
| Queued | Written to the outbox | The planner |
| Sent | The relay or provider accepted it | SMTP 250, HTTP 2xx |
| Delivered | Reached the device | Not in the first release: the node opens no listener and polls no service, so a paging service keeps its own delivery reports |
| Failed | Refused, or undelivered after 24 hours (7 days for the monthly site summary) | The sender |
| Opened | The person signed in through that link | The node itself, after sign-in |
| Acknowledged | The person acknowledged the occurrence | Alarm handling |

“Opened” is the only receipt a person cannot fake from outside, and the only one shown as proof that someone saw it. There is no email open tracking. The alarm page shows anyone who may read the alarm who was told, by which channel, and the result, never the address. The full timeline, with contact method ids, is read by Auditor and Administrator, and by each person for their own deliveries.

### Retries and fallback

- Retries back off from 10 seconds to 15 minutes; after 24 hours a message is marked undelivered (alarm note), and the monthly site summary after 7 days. A message for the assistant ends sooner (“The end of day brief and messages for the assistant”).
- After 5 failed attempts in a row a destination is marked failing, and a Node alarm shows in the workspace only.
- **Outbox cap.** Each destination holds at most 10,000 rows and 64 MiB (proposed, inside the node-store budget of the performance budget note). When it is full, the planner first drops the rows for the assistant, in its own write. Then the lowest priority is folded into a digest, then Low and then Medium rows are dropped, except the monthly site summary, which is never folded or dropped and gets no row while the outbox is full (“The monthly site summary”); Critical is never dropped or delayed to make room for lower, and every fold or drop is journaled with a count. If only High and Critical rows remain, High rows are folded into one digest per recipient, and Critical rows may use a reserve of 1,000 rows above the cap; past that the planner stops at its cursor, nothing is lost from the journal, and a Critical Node alarm is raised, as when the outbox store is full.
- **Fallback by person.** Each person’s contact plan lists channels in order. If a message to that person on one channel fails or stays unsent for 2 minutes while its destination is failing, the next channel in their plan is tried. A Critical message to an on-call person always uses at least two channels where the person has two.
- **Fallback by step.** A route step may name a fallback destination for when its own is failing, such as the paging service’s webhook when the mail relay is down.

### When the node or the network fails

| Failure | What happens | What a person sees |
| --- | --- | --- |
| Node restarts with messages queued | Each is delivered once more at most, with the same delivery id. Escalation steps whose time passed run at once, coalesced per person | Nothing extra beyond one “while the node restarted” line |
| Mail relay down for two days | Email queue fills to its cap, lowest priority folded or dropped first and never Critical before lower, Node alarm in the workspace, people with a second channel are reached on it | A Node alarm; receipts show “failed” |
| Site internet down | Every outbound channel queues. An open workspace page still shows and announces alarms on site | A Node alarm “notifications not leaving the site” with the queue length |
| Outbox store full or not writable | The planner stops at its cursor, so nothing is lost; the journal keeps every transition. The node raises a Critical Node alarm in the workspace | The list stays true; messages resume from the cursor when the store recovers |
| Node down or hung | Nothing is sent. systemd restarts a hung node. The optional heartbeat stops, so an outside monitor the site chooses raises the alarm | Their monitor’s message, not Kelva’s |
| Node clock not trusted | Quiet hours do not apply; escalation runs early rather than late. A message for the assistant waits instead ([assistant-and-operator.md](assistant-and-operator.md)) | More messages about alarms, never fewer |

The heartbeat (alarm note) is the open answer to a dead node, and carries the newest audit chain head (threat model F10). It goes to an address the site chooses, such as its own monitoring system or any uptime service that alarms on silence. A site with no outside monitor cannot learn of a dead node from the node, and the setup screen says so in those words.

Gap N2: a local annunciator, a horn or beacon in the plant room driven by a binary output when Critical alarms go unacknowledged with no outbound path, would close the “site internet down at night” hole. It is a write to equipment, which the alarm note rules out for alarms, so it needs its own decision and the command path. Not in the first release.

## Personal preferences and language

Each person sets how they are reached, inside limits the site sets per role, so nobody can opt out of being told while they are on call.

### What a person sets

| Preference | Default | Site limit |
| --- | --- | --- |
| Contact methods | The account’s email | Each verified before use |
| Contact plan per priority | Critical: push and the site’s paging service, where it has one, at once. High: push and email. Medium: email. Low: held digest | While on call, Critical and High need at least one channel that is not email |
| Personal quiet hours | None | Cannot hold back Critical while on call |
| Digest time | 07:00 site time | None |
| Morning brief | Off; on for the Operator role if the site says so | None |
| End of day, and the end of day brief (v0.11) | 16:00 site time. The brief is off; on for the Operator role if the site says so | None |
| Let the assistant interrupt me, and at most how often (v0.11) | Off; the site’s number | Only the person turns it on, and may set a lower number than the site’s. The rules are in [assistant-and-operator.md](assistant-and-operator.md), “When it may interrupt” |
| Hours in which the assistant stays quiet (v0.11) | None; asked for when the person lets it interrupt, with 22:00 to 06:00 offered | They hold only the assistant’s messages, never an alarm. Personal quiet hours stay as they are |
| Subscriptions | The role’s defaults | None |
| Let my assistant add notices for me (v0.11) | Off | Only the person turns it on. The rules are in [agent-tools.md](agent-tools.md), “A notice for the person it works for” |
| Monthly site summary by email | Off | The site switch. Only the person turns it on; it goes at their Digest time |
| Mute an occurrence | None | Mutes that person for that occurrence only; the route still runs; not for Critical while on call |
| Language, units, number and date format, 12 or 24-hour clock | The site’s settings | The first release ships English only |

Preferences are operated fields in the identity note’s terms: edited live, journaled, with no draft and publish. An Administrator may set them for a person, and the journal records who did; the monthly site summary, the permission for an assistant to add notices and the one for it to interrupt they may only turn off.

### Language and units per recipient

The workspace renders in the browser from codes and data. Messages that leave the node are the one place the node builds words itself, so each is rendered per recipient:

- **Text** from a message catalogue keyed by message id, in the recipient’s language, with the site’s language as the fallback. The candidate library is Project Fluent’s `fluent-bundle` 0.16.0, MIT OR Apache-2.0. A pseudo-locale test renders every message with lengthened, accented text to catch strings built by hand.
- **Site data stays as written.** Alarm names, place names and response steps are what the site typed; they are not translated.
- **Values** in the recipient’s units, with the point’s own unit kept in the webhook body, as the units note decided for the API.
- **Times** in the site’s zone, with the zone’s abbreviation, because the person acts on the building’s clock. “12 min ago” beside it covers a person who is travelling.
- **Short form length** is counted after rendering, at 160 characters, so a paging service can send it as one text message; names are cut first, never the priority or the link.
- **Webhooks** are machine readable and not localized: codes, the point’s own units, UTC times with the offset.

## Audit, storage, AI and agents

The journal can answer “who was told about this, when, how, and what did they do” for any occurrence, years later, without keeping anyone’s phone number in it.

### What is journaled

| Entry | Holds |
| --- | --- |
| `notify.planned` | The journal entry it answers, the route and step, each recipient resolved and why (rota and who was on call, responsibility, role), who was skipped and why (quiet hours, muted, not verified; for the monthly site summary also no access, no verified address, no mail relay, switched off, newer month) |
| `notify.attempt` | Delivery id, destination, contact method id, channel, the first and last attempt with their results and the count between, provider’s message id, a digest of the body. Every attempt is kept in the `delivery_attempt` table, pruned with the outbox |
| `notify.receipt` | Delivered, failed, opened, with time |
| `notify.digest` | The delivery ids a digest replaced |
| Changes | Routes, steps, rotas, cover, responsibility, destinations, contact methods, preferences, mutes: before and after, who, and a reason where the right requires one |

No `notify.reply` entry exists until question 2 is answered. The `notify.*` kinds are added to the journal’s kinds (AIO-79), and each new table’s id prefix to the register in `kelva-base`, by the build issue that creates it.

The email address or push device itself lives in the person’s contact record, not the journal; the journal names the contact method id. Deleting a person’s contact method leaves the history readable as “email to a removed address”. Message bodies are not kept beyond their digest, because the occurrence and the person’s settings at that time rebuild them.

Readers: anyone with Read audit, and each person for their own deliveries, as the lifecycle note set. An occurrence’s notification timeline is one read operation and part of its export for an incident review.

### Storage and crate

Tables in the node store: `route`, `route_step`, `rota`, `rota_member`, `rota_cover`, `responsibility`, `contact_method`, `contact_plan`, `subscription`, `quiet_hours`, `destination`, `notify_cursor`, `security_fold`, `escalation_due`, `delivery_attempt`, plus the outbox’s own tables from AIO-316. They count against the node-store budget in the performance budget note.

Settled with the build lead on 2026-12-20: notification is a module of `kelva-alarms`, as the alarm note placed it, not a new crate. It reads the journal for every notifiable kind (fault cases, proposals, overrides, demand events, integration events), so it needs only the journal in `kelva-base`. It reads schedules and calendars through an interface it declares, which `kelva-node` wires to `kelva-schedules`, so the services stay siblings. The egress guard reaches it the same way.

Candidate libraries, to be checked against `deny.toml` when the build issues start: `lettre` 0.11.26 (MIT) for mail, over a connection that the egress guard has made, which only its low-level connection takes (`AsyncSmtpConnection::connect_with_transport`; its usual transport connects by itself and would go around the guard), and with 0BSD added to `deny.toml` for its `quoted_printable` (AIO-98); `web-push-native` 0.6.0 (MIT OR Apache-2.0) for web push encryption and VAPID, which leaves the HTTP request to the node’s own client; `fluent-bundle` 0.16.0 for catalogues. HTTP goes through the node’s own client on `hyper`, not `reqwest` ([threat-model.md](threat-model.md), F6; owner, 2026-12-23). Read from crates.io on 2026-12-19; the licences and advisories checked on 2026-12-23.

### AI on and off

With AI off, everything in this note works: routes, rotas, channels, digests and the morning brief are fixed logic over the journal. With AI on, the assistant may add a labelled paragraph to a brief, and from v0.11 the node may send a message for it between briefs. Nothing in notification waits for a model.

### Agents

| Agents may | Agents may not |
| --- | --- |
| Read routes, rotas, who is on call, receipts and the notification timeline | Send a notification on their own (alarm note, decided) |
| Propose a route, rota or subscription change for a person to accept, security notices apart | Change routes, rotas, cover, responsibility, destinations, profiles, the security contact or anyone’s preferences, but for the row below |
| Turn on a subscription for the person it works for, where that person has allowed it; never security notices or the monthly site summary (owner, 2026-12-24, AIO-157) | Turn on a subscription for anyone else, or turn one off or change it for anybody |
| Ask for a person’s attention through the proposals inbox, which notifies by that person’s subscription, and through a remark on the Now page. The node decides whether a message goes out for either ([assistant-and-operator.md](assistant-and-operator.md)) | Acknowledge, reply to a code, mute or pause an escalation |
| Write the labelled paragraph of a morning brief, where the site turned that on | Read contact details |

## Cases the tests must cover

Each row is a scenario test on the simulation bench, with a fake mail relay and a fake webhook receiver, and belongs to the build issue named in its first column; that issue carries it. The closing notify test (AIO-529) runs them end to end.

| Issue | Scenario | Expected |
| --- | --- | --- |
| B1 | Rota handoff at 18:00 while a step is due at 18:00:30 | The step resolves the new person; the journal names the rota and who was on call |
| B1 | High alarm returns to normal before acknowledgement | Escalation stops; one “cleared” message to everyone told |
| B1 | High alarm ended by a rule edit before acknowledgement | Escalation stops; one “ended: rule changed, by <who>” to everyone told; never “cleared” |
| B1 | Critical alarm clears before acknowledgement | Escalation runs on until acknowledged |
| B1 | Ownership passed to another person | Escalation neither restarts nor pauses; the new owner is told at once |
| B1 | Rule edited while the occurrence stays active | The chain keeps its start time and follows the new route; no step runs twice |
| B1 | Alarm in commissioning | Only the job’s team is told, through the mark’s route override; the chain is not stopped |
| B1 | Maintenance window that does not name a Critical alarm | The Critical alarm notifies as usual |
| B1 | Last step reaches nobody | The role of last resort is told; if it too reaches nobody, a High Node alarm “alarm reached nobody” |
| B1 | Node restarts with 3 escalation steps overdue | Each runs at once, one message per person, same delivery ids for anything already queued |
| B1 | Occurrence ended while the node was down | Its overdue steps wait for the first evaluation, which finds it ended; no step is sent, and its end message goes once |
| B1 | Node paused by its hypervisor for 20 minutes | Lost time is reported; due steps run at once; the outage is long, so each recipient gets one summary |
| B1 | Critical ended by a rule edit by a person with the Shelve Critical right | Escalation stops; “ended: rule changed, by <who>”; never “cleared” |
| B1 | High alarm with every recipient muted | The role of last resort is told |
| B4 | Low alarm in quiet hours | Held for the digest; nobody is woken and no Node alarm is raised |
| B1 | Restore with automation stopped | Each recipient gets one summary; no step-by-step messages |
| B1 | Node clock steps back 1 hour | Due times measured on the boot clock; no step runs twice and none is skipped |
| B1 | Commit outcome not known | The planner reads back its rows; the step is sent exactly once |
| B2 | Responsible person at the building, none at the floor | The building’s person is told |
| B2 | Step filtered to building A, alarm in building B | The step does not take it |
| B3 | Recipient’s language has no catalogue entry for a message | Site language used; the pseudo-locale test catches the missing id in the gate |
| B3 | Alarm name with a line break and a mail header in it | Header unchanged; the name appears in the body only |
| B3 | Long names in the short form | Names cut; priority and link kept; 160 characters at most |
| B3 | Test message on each channel and form | Marked as a test in every form |
| B4 | Every recipient of a step in personal quiet hours | The step falls through to the next step at once; held items reach the digest |
| B4 | Critical at 03:00, on-call person has personal quiet hours | Told at once on two channels; quiet hours do not apply |
| B4 | Schedule behind class quiet hours has bad quality | Quiet hours do not apply; every step that could run does |
| B4 | Contact method never verified | Never used; the step journals “skipped, not verified” |
| B4 | 6th verification email in a day | Refused |
| B5 | Two people told of the same alarm | Different delivery ids |
| B5 | Reminder to the same person | A new delivery id |
| B5 | Made-up delivery id in the link | Nothing recorded |
| B5 | Delivery id of another person in the link | Ignored after sign-in; no “opened” for either person |
| B5 | Link opened and acknowledged | Only that occurrence is acknowledged |
| B5 | Forwarded email link opened by a stranger | A sign-in page; no information beyond the link’s own text; no receipt recorded |
| B5 | Remote sign-in from the link without a second factor | Refused; the alarm is not acknowledged |
| B5 | Provider host resolves to a private address, or redirects | Refused by the egress guard |
| B5 | Mail relay down two days; person has the paging service in their plan | Email marked failed; paging webhook sent within 2 minutes, naming the person’s handle; workspace-only Node alarm |
| B5 | Paging service webhook answers 500 for an hour | Retries with backoff; failing after 5 in a row; each person falls back to their next channel; workspace-only Node alarm |
| B5 | Outbox full with Low and Critical rows waiting | Low folded or dropped and journaled with a count; Critical sent |
| B5 | Outbox full with only High and Critical rows | High folded into one digest per recipient; Critical uses the reserve; past it the planner stops at its cursor with a Critical Node alarm |
| B5 | Outbox store not writable | Planner stops at its cursor; Critical Node alarm; resumes with no gap and no duplicate delivery id |
| B5 | Person off site with no way in | Told; escalation continues; no reply path exists |
| B6 | Flood on: 200 alarms in 5 minutes | Each recipient gets one flood digest per 10 minutes; Critical singly; nothing lost from the journal |
| B6 | Flood off | The last flood digest goes at once; single messages resume |
| B6 | Chatter on, then off | One “chattering” notice, then one “settled” notice with the count; no message per transition |
| B6 | Recipient passes 10 messages in 10 minutes, then a Critical arrives | Rate digest for the rest; the Critical goes singly |
| B6 | Digest of 300 items | 50 listed, a count of the rest and a link |
| B6 | Occurrence I own reaches the 12-hour flag | The owner is told once |
| B7 | Phone page actions | Acknowledge, add a note, pass to and take over; shelving and commands only on the full page |
| B8 | Rota empty for the next shift | Medium Node alarm days ahead; at run time the step is skipped and the next step runs at once |
| B8 | Rota handoff across a daylight saving change | The handoff moves with the site’s clock |
| B12 | Assistant paragraph containing a URL or markup | Stripped; the only link is the node’s own |
| B12 | No paragraph is there, or the newest cites a record that this reader may not read | The brief goes without one |
| B14 | Node off from the 31st to the 3rd | The summary goes once after the month closes and says it is late |
| B14 | Node off for three months | Three months closed; one message, for the newest, naming the other two |
| B14 | The node stops after the relay accepted and before it recorded that | At most one more message, with the same delivery id |
| B14 | Restore from a backup made before the send | At most one more message, which says the node was restored |
| B14 | Mail relay down for 25 hours, and for 8 days | Sent when it returns; undelivered after 7 days, shown on the person’s site summary |
| B14 | No mail relay, then a relay that is removed | The preference is refused with the reason; “skipped, no mail relay” |
| B14 | Outbox at its cap on the 1st, with alarms waiting | The alarms go first; the summary waits, whole |
| B14 | The person passed 10 messages in 10 minutes | The summary goes on its own, not in the rate digest |
| B14 | Quiet hours until 08:00, summary due at 07:00 | It goes at 08:00 on its own, not in the held digest |
| B14 | The clocks change on the 1st, and the Digest time falls in the skipped or the repeated hour | One message |
| B14 | A subscriber’s access ended on the 30th; an address removed while the row is queued | Not sent; journaled with the reason |
| B14 | A subscriber who may read one building of three | That building’s figures only, and no total that counts another |
| B14 | A subscriber from an outside party, email in full form | The minimal form; a remote sign-in through the link outside an access window is refused, unless that grant has standing remote access |
| B14 | A company whose name was erased before the send | “Removed company” |
| B14 | Email marked minimal | Site short name, the fixed line and the link only |
| B14 | A role default or an Administrator turns the summary on for someone | Refused |
| B14 | The site switch is turned off while rows are waiting | None is sent |
| B14 | A section of 300 rows; names of 500 characters | 50 rows and a count; names cut; the message within 64 KiB |
| B14 | Equipment name with a line break, a mail header and a URL in it, listed as fixed | Header unchanged; the only link is the node’s own |
| B14 | One work item, titled with a person’s name | Its id, equipment and times; the title is nowhere in the message |
| AIO-971 | Each v0.9 row of “Security notices”, made from the workspace, the API and, where there is one, the box | One notice to each Security administrator and the security contact; none to operators; no push, webhook or paging, whatever a contact plan says |
| AIO-971 | An agent asks for any of those changes, to set the security contact, or to turn notices off | Refused, with no proposal; no notice of a change that did not happen |
| AIO-971 | Nobody holds the Security administrator role, or nobody who holds it can be reached | The Administrators are told |
| AIO-971 | 1,000 failed sign-ins in a minute lock 200 accounts, none with an access role; a new Administrator is made and an Administrator's account is locked in the middle | One lockout notice, then one summary with the other 199 and the first 50 names; the other two each go at once, as their own kinds |
| AIO-971 | The lockouts go on for three hours, with a node restart in the second | After the first summary, one an hour, none lost and none twice; an hour with none ends it |
| AIO-971 | One person ends the access of 30 people in a minute, one of them the Security administrator | One notice and one summary with the count and who did it; the Security administrator's loss of the role is a notice of its own |
| AIO-971 | An outside Administrator takes the role from the only Security administrator, on an owner-held site: by End access, a changed grant, a publish, an import and a restore, each in turn | Each time that person, the owner administrators and the security contact are told |
| AIO-971 | An import of the `access` section, or an edit of a role, gives somebody an access role | The same notice as for a grant |
| AIO-971 | Owner-held; the site's own Security administrator has no verified address, and an outside one has | The owner administrators are told too |
| AIO-971 | Owner-held; nobody of the owner's side has a verified address | The outside recipient is told; the page says that notices reach nobody of the owner's side |
| AIO-971 | Owner-held; the last reached person of the owner's side turns theirs off, while an outside person still gets them | Refused |
| AIO-971 | The last person who gets security notices turns them off, with no security contact | Refused |
| AIO-971 | An outside Administrator sets the security contact | It gets its copy, and does not count as the owner's side until an owner administrator confirms it |
| AIO-971 | An outside Administrator asks for the full text for the contact, on an owner-held site | Refused: `access_needs_owner_administrator` |
| AIO-971 | An outside Administrator set the contact with the full text before the site was owner-held; later their access ends, and nobody has confirmed the contact | From the first sign-in of an owner administrator its copies name nobody, and the contact stays on the list to confirm |
| AIO-971 | An outside Administrator changes the address of a contact that had the full text | The new address gets the nameless copy and waits on the list to confirm |
| AIO-971 | Owner-held; the only owner administrator turned theirs off, and the site's own Security administrator loses their verified address | The owner administrator is told all the same |
| AIO-971 | The security contact is changed | The old address and the new one are told; neither copy names a person unless the full text was chosen |
| AIO-971 | An Engineer changes the default subscriptions of the Security administrator role, or sets email to the minimal form | Security notices still go, in their full form |
| AIO-971 | An Administrator points the mail relay at a host that accepts and drops everything, or removes it | The notice goes out through the relay as it was. The change itself succeeds |
| AIO-971 | The same, with the old relay down | Undelivered after 24 hours, whatever the new relay said; each recipient sees it at their next sign-in |
| AIO-971 | Somebody gives themselves an access role and at once restores an older bundle, before the notice was sent | The carried notice and the restore notice both go to the recipients of both stores |
| AIO-971 | A rollback to the build before | The same comparison and the same carrying over |
| AIO-971 | The mail relay is down when a trust anchor is added | The change succeeds; the notice arrives when the relay returns, once, a restart in between included |
| AIO-971 | No recipient has a verified address | Journaled as skipped; the page says that security notices reach nobody |
| AIO-971 | An account whose name holds markup and a web address is locked | The name comes out as plain text with neither |
| All | Agent calls any send, mute, pause or preference operation | Refused; not offered as a tool |
| AIO-157 | An agent proposes a notice for the person it works for, who has allowed it | Turned on without a press, in the digest and never at once; journaled with the agent and the person, shown with an undo |
| AIO-157 | The same with the permission off, for somebody else, for a security notice, or after an undo | Not added. It waits as a proposal, or is refused where agents may not propose it |

## Owner questions

One at a time, each with a recommendation.

| # | Question | Recommendation | Status | Answer |
| --- | --- | --- | --- | --- |
| 1 | Build on-call rotas into the node in the first release? | Yes, at v0.4 (now v0.9 Notify): weekly handoff or a schedule, cover, a 7-day look-ahead alarm. A paging service stays reachable by webhook | Decided | Decided 2026-12-19: built in at v0.4, as recommended |
| 2 | May a reply code by SMS, chat or voice pause escalation, where nobody can reach the node from outside? | Yes, at v0.4 (now v0.9 Notify): by outbound polling only, one 30-minute pause per occurrence (15 for Critical), never an acknowledgement | Open | Deferred 2026-12-19 (decide later): v0.4 ships without reply codes; providers are send-only; B11 is not cut |
| 3 | Build SMS, voice and chat in, or keep them behind a webhook? | Build them in at v0.4 (now v0.9 Notify) as provider profiles: data files, the site’s own account, one pinned host each | Decided | Decided 2026-12-19: webhook only, not as recommended. SMS, voice and chat go through the site’s paging or messaging service; the webhook names the recipient and carries a short\_text field |
| 4 | How much alarm detail leaves the site by default? | Full form by email and webhook, short form by web push and in the webhook’s short\_text field, and a minimal form any site can choose per channel | Decided | Decided 2026-12-19: as recommended |
| 5 | Send the morning brief outside the workspace in the first release? | Yes, at v0.4 (now v0.9 Notify), by email or push, chosen per person; the factual summary always, the AI paragraph only where AI is on | Decided | Decided 2026-12-19: as recommended |
| 6 | May class quiet hours hold a High alarm for a whole night? | Yes: the class author chose it, and the route’s last resort still applies | Open | To ask before v0.9 Notify is Ready |

## Gaps

| Id | Gap | Where it goes |
| --- | --- | --- |
| N1 | “Responsible for a place” is a new assignment of a person to a place; the site model and identity notes do not have it | Site model and identity, as an amendment |
| N2 | A local annunciator for Critical alarms when nothing can leave the site would need a write to equipment, which alarms may not make | Its own decision, after the first release |
| N3 | Off site, with no way in, a person can be told but cannot acknowledge | Accepted for the open product; a site that wants more gives its people a VPN. Reply codes are not built while question 2 is open |
| N4 | A site with no paging or messaging service reaches people off site only by email and web push; no SMS or call comes from the node | Owner decision 2026-12-19 (webhook only) |
| N5 | Web push on a phone needs the node’s certificate trusted, egress to the browser makers’ push services, and, on some phones, the workspace installed to the home screen | Setup checklist and exposure statement |
| N6 | A contractor on a rota may have no account; identity has no contact-only person | Identity, as an amendment |
| N7 | Layered rotas, follow-the-sun, shift trading by request, and BACnet notifications out are not built | Later |
| N8 | Catalogues exist, but only English is written | Later, per demand |

## Open core

Everything in this note is open and works on one node with no cloud: routes, rotas, every channel through the site’s own accounts, digests, the morning brief, receipts and audit. Reserved for a paid portfolio service and not designed here: a hosted relay, and rotas or alarm consoles across sites.

## Build issues

| Id | Issue | Project | Milestone |
| --- | --- | --- | --- |
| B1 | Notification planner on the journal: cursor, escalation due times, subscriptions, the seam entries (AIO-427) | Site services | v0.9 Notify |
| B2 | Recipients: persons, roles, “responsible for”, route filters by place, equipment and priority (AIO-428) | Site services | v0.9 Notify |
| B3 | Per-recipient rendering: catalogues, full, short and minimal forms, short-form length, pseudo-locale test (AIO-429) | Site services | v0.9 Notify |
| B4 | Contact methods with verification, contact plans, personal quiet hours, mutes (AIO-430); the preferences page (AIO-524) | Site services and Web workspace | v0.9 Notify |
| B5 | Receipts, fallback by person and by step, the notification timeline read (AIO-431); “who was told” on the alarm page (AIO-525) | Site services and Web workspace | v0.9 Notify |
| B6 | Digests: held, flood, rate, subscription (AIO-432) | Site services | v0.9 Notify |
| B7 | Phone alarm page and remembered phone sessions | Web workspace and Node platform | v0.9 Notify |
| B8 | On-call rotas: handoff rules, cover, look-ahead, “who is on call”, Now page line (question 1; AIO-434) | Site services | v0.9 Notify |
| B9 | Not cut: SMS, voice and chat stay behind a webhook (question 3). The recipient handle and short\_text field are part of B5 | Site services | None |
| B10 | Web push: VAPID keys, device subscriptions, service worker (AIO-435) | Site services and Web workspace | v0.9 Notify |
| B11 | Reply codes and the escalation pause (question 2). Not cut until question 2 is answered | Site services | None |
| B12 | Morning brief delivery (question 5; AIO-436) | Site services | v0.9 Notify |
| B14 | Monthly site summary by email (AIO-948) | Site services | v0.9 Notify |
| AIO-1255 | The end of day brief, the two set times, and messages for the assistant | Site services | v0.11 Agents |
| AIO-971 | Security notices: the rows, the security contact, the folding rule | Site services | v0.9 Notify |

The bench scenarios that were B13 now sit with the issue each tests, in the table above.

Amendments with them: AIO-98 loses “no on-call rota” if question 1 is yes and points at B1 to B6; AIO-316 lists the notification channels and the integration events as its destinations; the alarm note gains this note’s seam; the exposure statement (AIO-268) lists notification hosts.

## Sources and what was checked

- Accepted Kelva design notes on the `development` branch, read on 2026-12-19: alarms and events, operator workspace, API and agent interface, configuration and identity, node lifecycle and security, AI-optional control.
- The threat model and the units, locale and time notes, 2026-12-19, and the operator’s day review.
- Linear AIO-98 and AIO-316, read on 2026-12-19.
- The [alarm handling](alarm-handling.md) note, section “The seam with notifications and escalation”, agreed 2026-12-19.
- crates.io, 2026-12-19: [lettre](https://crates.io/crates/lettre), [web-push-native](https://crates.io/crates/web-push-native), [fluent-bundle](https://crates.io/crates/fluent-bundle), [reqwest](https://crates.io/crates/reqwest).
- Not checked here, from working knowledge: the web push RFCs (8030, 8291, 8292), which phones need a home-screen install for web push, and any paging service’s webhook format.

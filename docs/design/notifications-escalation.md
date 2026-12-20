# Kelva notifications and escalation (AIO-426)

Exported on 2026-12-20 from the note accepted on 2026-12-19 (AIO-426). This file is now the source: amend it by pull request.

Accepted by the owner on 2026-12-19. All five owner questions are answered; question 2 is deferred.

**Since acceptance.** Question 2 (reply codes) stays open and is to be asked again before v0.4, when rotas and the outbound channels are built. [alarms-events.md](alarms-events.md) still describes routes and delivery as first written; where it differs from this note, this note is the later one and wins.

Kelva tells the right person about an alarm on the node alone, with no cloud service, and keeps telling more people until someone acknowledges it in a signed-in session. This note designs who is told, how, when, and what is recorded. It extends the accepted alarms and events note (AIO-10), whose routes, queues, email and webhook it keeps.

## Summary

- **The workspace is the truth; every other channel is a copy.** A message never carries a credential and never changes an alarm on its own.
- **Only alarms escalate.** Every other notice (work items, proposals, overrides ending, demand events) is a subscription that is told once, or folded into a digest.
- **Routes resolve people, not addresses.** A step names a person, a role, an on-call rota or “responsible for this place”, filtered by place, equipment class and priority. The node works out who that is at the moment the step runs.
- **On-call rotas are built in**, with handoffs, cover and a warning when a rota will be empty. A paging service is still reachable by webhook.
- **Channels:** workspace, web push, email, signed webhook and work item. SMS, voice, chat and paging reach people through a service the site already runs, by webhook. All outbound traffic goes through the node’s one egress guard.
- **Acknowledging needs a session.** A link opens the alarm page; the person signs in by the site’s rules (a second factor for every remote sign-in). Where nobody can reach the node from outside, a reply code may pause escalation, but it is never an acknowledgement.
- **Fails toward telling people.** Quiet hours, personal preferences and empty rotas can move a message to a digest or the next step, never drop it. A dead node is caught by the heartbeat.
- **Each person reads their own language, units and time format,** from site defaults and personal overrides. The first release ships English, through catalogues.
- **Everything is journaled:** who was told, by which channel, with what result, who opened it and who acknowledged. Agents read and propose; they never send, mute or acknowledge.

## Scope and what is already settled

This note covers notification in feature set FS-12 and the morning brief of story S14. It is design only. Hosted relays and paid services are outside it: every part here works on one site node with no cloud.

### Settled elsewhere, kept as is

| Settled | Where | What it means here |
| --- | --- | --- |
| A class holds a route of ordered steps; later steps run after a delay while unacknowledged | Alarm note, AIO-98 | Kept. Routes gain recipient kinds and filters |
| Per-destination durable queue, at-least-once, delivery id from alarm, occurrence and transition, backoff 10 s to 15 min, undelivered after 24 h | Alarm note, AIO-98 | Kept as the delivery rules of the one outbox |
| One outbox for every push delivery, bounded, signed, failures visible, health as points | AIO-316 | The notification channels are destinations of that outbox |
| Quiet hours by a schedule or calendar; a bad schedule value means quiet hours do not apply; Critical ignores quiet hours | Alarm note, schedules note | Kept, and extended to personal quiet hours |
| No acknowledgement by email reply; no user template language | Alarm note | Kept. A reply code may pause escalation (owner question 2), never acknowledge |
| Agents may not acknowledge, shelve, change routes or send a notification on their own | Alarm note, decided | Kept, and extended to rotas and preferences |
| A second factor is required for Administrator, Engineer and every remote sign-in | Threat model, question 1 | Acknowledging from a phone off site therefore needs a second factor |
| One egress guard: resolve and pin the address per connect, refuse private ranges unless allowed, no redirects, strip line breaks from mail headers | Threat model F6 | Every channel goes through it |
| “Since you were last here” is the AI-off twin of the morning brief | Operator workspace note | This note adds its delivery outside the workspace |
| Units: site default plus personal override. Locale, clock format and week start: site setting plus personal override. English only, through catalogues | Operator workspace and units, locale and time notes | Messages are rendered per recipient with these |
| The node holds as little personal data as it can; audit is readable by Auditor, Administrator and the person themself | Node lifecycle and security note | Contact details are kept apart from delivery records |
| No product names where a general term will do | Owner, 2026-12-19 | A paging or messaging service is named by kind, never by product |

### What this note changes

The alarm note said on-call rotas would not be built in the first release. They are now built in at v0.4 (owner question 1, decided). SMS, voice, chat and paging stay behind a webhook, as the alarm note said (owner question 3, decided); web push is the one new channel the node sends itself. It also moves the emailed morning brief from “Next” into v0.4 (owner question 5).

### The seam with alarm handling

The sibling note on alarm handling ([alarm-handling.md](alarm-handling.md)) owns the alarm record: states, transitions, acknowledgement, shelving, suppression, out of service and their rights, chatter and flood detection, the attention list and work items. This note owns what happens once a notifiable entry is in the journal: who is told, how, when, and the record of it.

1. A class names a route by id. Routes, rotas, quiet hours and preferences are notification objects.
2. The notification planner reads the node journal by sequence number with a durable cursor, and writes its outbox rows and its cursor in one transaction. Nothing is lost across a restart, which is the guarantee “queued with the transition” gave, and fault cases, proposals and node conditions use the same machine.
3. Escalation stops on acknowledgement, read from the journal.
4. Acknowledging from a notification is the alarm service’s acknowledge operation, reached through a link and a session. This note owns the link and the sign-in; the alarm note owns what acknowledge means.

Agreed with the alarm handling note on 2026-12-19. It adds: no “responding” state, since acknowledgement already names the person who owns the response; an occurrence owner, set by acknowledge and moved by “pass to” or “take over” (entry \`alarm.owner\_changed\`), which never touches escalation; and published facts this note routes on: \`alarm.flood\_on\` and \`flood\_off\`, \`chatter\_on\` and \`chatter\_off\`, presentation changes, and case attach and detach. In maintenance means no notices. In commissioning sets alarms out of service and routes them only to the job’s team, through a route override keyed by that mark, which this note owns. Work items belong to alarm handling; sending one to a maintenance system is an integration event through the same outbox, with integration subscriptions owned by the API note.

The node is the default notifier for every kind of alarm, mirrored controller alarms included, because a site may have no other supervisory system (owner decision on the alarm handling note, 2026-12-19). A site may set a kind of alarm to “the BMS notifies”; alarm handling then marks those occurrences in the journal, and the planner sends nothing for them.

## Who gets told

A route step names who, and the node resolves that to people at the moment the step runs, so a handoff at 18:00 changes who is told without editing any route.

### Recipient kinds

| Recipient | Resolves to | Example |
| --- | --- | --- |
| Person | That person | The chief engineer |
| Role | Everyone holding one of the six node roles, optionally only those responsible for the place | Every Operator |
| Responsible for the place | People named responsible for the alarm’s place, found by walking up the place tree from the point to equipment, space, floor, building and site; the nearest level that names someone wins | Building B’s technician, else the site’s facility manager |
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
| Stops on | Acknowledgement, which also sets the occurrence’s owner. A return to normal before acknowledgement stops it for High, Medium and Low, and one “cleared” message goes to everyone already told; a Critical chain runs on until acknowledged. Shelving, suppression, out of service, folding under a case (unless Critical) and a superseded occurrence also stop it. Passing ownership never restarts or pauses it |
| Shelved or suppressed | Pending steps are cancelled; nothing more is sent until the alarm returns |
| Everyone skipped | If every recipient of a step is in quiet hours, muted or not on call, the step counts as run with nobody told, and the next step runs at once. A step that reaches nobody never holds the chain |

*Diagram: Escalation runs until a person acknowledges (escalation chain · one loop per step)*

Each step resolves its people afresh, so a rota handoff between steps changes who is told next. Only acknowledgement, or one of the stop events above, ends the loop; a Critical alarm does not stop on clear.

The proposed default route for the Equipment class stays as the alarm note set it: the Operator role at once, the facility manager role after 15 minutes, the after-hours destination after 60. This note adds a default Critical route that starts with the on-call rota and the Operator role together, reminds every 5 minutes, and repeats its last step until acknowledged.

Timers are kept as due times in the store, against the node’s wall clock. After a restart, every step whose due time has passed runs at once, coalesced into one message per person. If the clock is not trusted, due times are measured from the boot clock and a step runs early rather than late.

## Channels

Every channel is a destination of the one outbox, and every outbound connection goes through the egress guard. Only the workspace needs no network beyond the site.

| Channel | First release | How | Limits |
| --- | --- | --- | --- |
| Workspace | v0.2 | The attention list, a counter in the header and a toast. An office console session (R8) may also sound a tone for Critical and High until acknowledged | Truth. Needs a session |
| Web push | v0.4, off until a site turns it on | The browser’s own push service, with the node’s VAPID key pair and an encrypted payload, so the push service sees only an endpoint and a time | Needs egress to the browser makers’ push services. A phone must have the workspace installed to its home screen, and must trust the node’s certificate |
| Email | v0.3 | The site’s mail relay over STARTTLS or TLS, plain text with a link | No acknowledgement by reply. No tracking pixel |
| Webhook | v0.3 | HTTPS POST of the stream’s event shape, signed over body and timestamp | As the alarm note set |
| Paging or messaging service | v0.3 | A webhook destination the site points at the service it already runs, which then sends SMS, calls or chat messages | That service owns its own delivery, replies and receipts |
| Work item | v0.3 | A class may open a light work item | Owned by alarm handling |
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

By default email and webhook carry the full form, and web push and the webhook’s short\_text field carry the short form; a site may switch any channel to minimal (owner question 4, decided 2026-12-19).

### On the phone

A notification opens `/alarms/<id>` in the installed workspace (the operator workspace note: phone is the same workspace, with no offline data). The alarm page on a phone puts, top to bottom:

1. A priority band with the alarm name and the place path, and “active 12 min” or “cleared 3 min ago”.
2. The value against its limit, with units in the person’s units, and a 1-hour sparkline.
3. Who owns it, or “not acknowledged”, and who has been told so far, with the channel and result.
4. Actions as large buttons within a thumb’s reach: Acknowledge (with an optional note, required where the class says), Pass to, and the response steps. Shelve and anything that commands equipment stay on the full page and follow their own rights.
5. The equipment’s “why” panel one tap away.

No action is taken by opening the link. Nothing on the lock screen beyond the short or minimal form.

## Acting from a notification, securely

A notification is a pointer, not a key: whoever holds the message learns that an alarm exists, and nothing more can be done with it. Acknowledging happens in a signed-in session under the same rules as at the desk.

### The link

- The link is the alarm’s stable address, `https://<node name>/alarms/al_…`, plus the delivery id as a query value. It carries no token, no session and nothing signed.
- After sign-in, the delivery id lets the node record “opened” against that delivery, for that person only. A delivery id that belongs to someone else is ignored, not an error.
- Opening the link takes no action. Acknowledge is a button press on the page, an Invoke on the named action, as the API note set.
- A forwarded email therefore gives the reader a link to a sign-in page, nothing more.

### Sign-in from a phone

- A remote sign-in needs a second factor (threat model, question 1). “Remote” is the session origin the identity note defines, so a phone on the site’s Wi-Fi follows the site rule and a phone on a VPN from home follows the remote rule.
- An installed phone may keep a remembered session: proposed at 30 days, ended after 7 days unused, ended at once by the person or an Administrator from the sessions list. The second factor is proved at the start of that session, not on every acknowledge.
- Acknowledge, note and pass to need a valid session only. Shelving, out of service and any equipment command keep their own freshness rules.
- If the identity provider is down, the linked local credential works as the lifecycle note decided.

### When nobody can reach the node from outside

The node opens no inbound path to the internet, and the open product has no relay. Off site, a person reaches the workspace only if the site gives them a way in, such as its VPN. Where it does not, an on-call technician at home can be told but cannot acknowledge, so escalation would keep calling more people while the first one is already driving in.

A possible answer, owner question 2, was a reply code that pauses escalation for 30 minutes, never acknowledges, and reaches the node only by outbound polling. It was deferred on 2026-12-19, and with SMS, voice and chat behind a webhook (question 3) the node has no channel to poll for replies. In the first release, a person off site with no way in is told and drives in; a paging service with its own acknowledgement may stop its own calls, but not Kelva’s escalation.

### Through the egress guard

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
| Class quiet hours | Engineering right, on the class, by a schedule or calendar | Every recipient of that class’s steps | Critical; any step when the schedule’s value is not good |
| Personal quiet hours | The person, as a weekly time range in the site’s zone | That person only | Critical while the person is on call; any step where the person is the only one left to tell |

What quiet hours hold back goes into that person’s next digest. If quiet hours would leave a step with nobody to tell, the step falls through to the next one, as under escalation.

### Digests

| Digest | When | Holds |
| --- | --- | --- |
| Held | At the end of the person’s or the class’s quiet hours | What quiet hours held back, grouped by place, then priority |
| Flood | While alarm handling has `alarm.flood_on`, every 10 minutes per recipient | New, cleared and still active counts by equipment, the five newest, and a link to the grouped list. Critical still goes out singly |
| Rate | When a recipient passes 10 messages in 10 minutes | As flood, for that recipient only |
| Subscription | Daily or weekly, at the person’s chosen time | Notices from subscriptions (below) set to digest |

A digest is one message with its own delivery id, listing the delivery ids it replaces, so a receiver that deduplicates can still match each item.

### Subscriptions, for everything that is not an alarm

Only alarms escalate. Every other notice is something a person subscribes to, told once, or folded into a digest:

| Notice | Default for whom |
| --- | --- |
| A work item assigned to me | The assignee, at once |
| A proposal waiting for my approval | People with the right to approve it, in the daily digest |
| An override, lease or out-of-service period I set ends in the next 24 hours or passed its review date | The person who set it, at once |
| A demand event announced or changed | The Operator role and the energy manager, at once |
| A comfort call follow-up due | Its owner, in the daily digest |
| A place or equipment I follow changes condition | Nobody by default; any person can follow any place |
| An update waiting, a backup made or failed | Administrators, in the daily digest (a failed backup is also a Node alarm) |

A site may change these defaults per role. A person may change their own, to any channel, or to off.

### The morning brief

The morning brief is the “since you were last here” summary of the operator workspace note, sent to a person at a time they choose instead of waiting for them to open the Now page.

- **AI off, always present.** The node builds it from the journal with no model: the fixed sections of the Now page (attention list, what changed since the last brief, overrides ending or past review, node conditions), the shift note, and who is on call today. It is complete on its own.
- **AI on, a labelled paragraph above it.** If the site has an assistant, it may add a short paragraph marked as written by the assistant, which cites the rows below it. If the assistant does not answer within 60 seconds, the brief goes without it and says so. The brief is never held for a model.
- **Bookmark.** Sending the brief does not move the person’s “since you were last here” bookmark; only “Mark as seen” in the workspace does, as the workspace note decided.
- **Channel.** Email, in full form, by default. A short form by push says “3 new, 1 Critical” and links to the Now page.
- **Data leaving the site.** The AI paragraph sends the brief’s rows to whatever model endpoint the site configured, under the AI settings that already govern the assistant. With AI off nothing leaves the site but the email itself.

The brief is sent outside the workspace from v0.4, by email or push as each person chooses (owner question 5, decided 2026-12-19).

## Delivery, receipts and what happens when things fail

Delivery keeps the alarm note’s rules and adds receipts, fallback between channels, and a clear account of each failure.

### How a notice travels

1. The planner reads the next notifiable journal entry by sequence number.
2. It finds the route (an alarm’s class, or the subscriptions for other notices) and the steps due now.
3. It resolves each step’s recipients at that moment: rotas, responsibility, roles.
4. It applies quiet hours, personal preferences and rate limits, and picks each person’s channels.
5. It renders one message per person and channel, in that person’s language and units.
6. It writes the outbox rows, the next due times and its cursor in one transaction.
7. A sender per destination takes rows in order, through the egress guard, and records each attempt.

### Receipts

| Receipt | Means | Comes from |
| --- | --- | --- |
| Queued | Written to the outbox | The planner |
| Sent | The relay or provider accepted it | SMTP 250, HTTP 2xx |
| Delivered | Reached the device | Not in the first release: the node opens no listener and polls no service, so a paging service keeps its own delivery reports |
| Failed | Refused, or undelivered after 24 hours | The sender |
| Opened | The person signed in through that link | The node itself, after sign-in |
| Acknowledged | The person acknowledged the occurrence | Alarm handling |

“Opened” is the only receipt a person cannot fake from outside, and the only one shown as proof that someone saw it. There is no email open tracking. The alarm page shows the receipts for each person told.

### Retries and fallback

- Retries back off from 10 seconds to 15 minutes; after 24 hours a message is marked undelivered (alarm note).
- After 5 failed attempts in a row a destination is marked failing, and a Node alarm shows in the workspace only.
- **Fallback by person.** Each person’s contact plan lists channels in order. If a message to that person on one channel fails or stays unsent for 2 minutes while its destination is failing, the next channel in their plan is tried. A Critical message to an on-call person always uses at least two channels where the person has two.
- **Fallback by step.** A route step may name a fallback destination for when its own is failing, such as the paging service’s webhook when the mail relay is down.

### When the node or the network fails

| Failure | What happens | What a person sees |
| --- | --- | --- |
| Node restarts with messages queued | Each is delivered once more at most, with the same delivery id. Escalation steps whose time passed run at once, coalesced per person | Nothing extra beyond one “while the node restarted” line |
| Mail relay down for two days | Email queue fills to its cap, oldest marked undelivered, Node alarm in the workspace, people with a second channel are reached on it | A Node alarm; receipts show “failed” |
| Site internet down | Every outbound channel queues. The workspace and an office console session still alarm on site | A Node alarm “notifications not leaving the site” with the queue length |
| Outbox store full or not writable | The planner stops at its cursor, so nothing is lost; the journal keeps every transition. The node raises a Critical Node alarm in the workspace and the console | The list stays true; messages resume from the cursor when the store recovers |
| Node down or hung | Nothing is sent. systemd restarts a hung node. The optional heartbeat stops, so an outside monitor the site chooses raises the alarm | Their monitor’s message, not Kelva’s |
| Node clock not trusted | Quiet hours do not apply; escalation runs early rather than late | More messages, never fewer |
| Provider’s status address unreachable | “Sent” stays the last receipt; replies cannot pause escalation | Escalation continues as if no reply came |

The heartbeat (alarm note) is the open answer to a dead node. It goes to an address the site chooses, such as its own monitoring system or any uptime service that alarms on silence. A site with no outside monitor cannot learn of a dead node from the node, and the setup screen says so in those words.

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
| Subscriptions | The role’s defaults | None |
| Mute an occurrence | None | Mutes that person for that occurrence only; the route still runs; not for Critical while on call |
| Language, units, number and date format, 12 or 24-hour clock | The site’s settings | The first release ships English only |

Preferences are operated fields in the identity note’s terms: edited live, journaled, with no draft and publish. An Administrator may set them for a person, and the journal records who did.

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
| `notify.planned` | The journal entry it answers, the route and step, each recipient resolved and why (rota and who was on call, responsibility, role), who was skipped and why (quiet hours, muted, not verified) |
| `notify.attempt` | Delivery id, destination, contact method id, channel, result, provider’s message id, a digest of the body |
| `notify.receipt` | Delivered, failed, opened, with time |
| `notify.reply` | A reply code accepted or refused, from which contact method id, and the pause it set |
| `notify.digest` | The delivery ids a digest replaced |
| Changes | Routes, steps, rotas, cover, responsibility, destinations, contact methods, preferences, mutes: before and after, who, and a reason where the right requires one |

The email address or push device itself lives in the person’s contact record, not the journal; the journal names the contact method id. Deleting a person’s contact method leaves the history readable as “email to a removed address”. Message bodies are not kept beyond their digest, because the occurrence and the person’s settings at that time rebuild them.

Readers: Auditor and Administrator, and each person for their own deliveries, as the lifecycle note set. An occurrence’s notification timeline is one read operation and part of its export for an incident review.

### Storage and crate

Tables in the node store: `route`, `route_step`, `rota`, `rota_member`, `rota_cover`, `responsibility`, `contact_method`, `contact_plan`, `subscription`, `quiet_hours`, `destination`, `notify_cursor`, `escalation_due`, plus the outbox’s own tables from AIO-316. The alarm note placed routes and the outbox in `kelva-alarms`. Because fault cases, proposals, overrides, demand events and integration events all pass through the same planner, this note proposes a services-level crate, `kelva-notify`, that reads the journal and depends on `kelva-schedules` and `kelva-base`, with no dependency on `kelva-alarms`. The build lead may keep it a module of `kelva-alarms` if a new crate costs more than it saves.

Candidate libraries, to be checked against `deny.toml` when the build issues start: `lettre` 0.11.26 (MIT) for mail; `web-push-native` 0.6.0 (MIT OR Apache-2.0) for web push encryption and VAPID, which leaves the HTTP request to the node’s own client; `fluent-bundle` 0.16.0 for catalogues; `reqwest` 0.13.5 with rustls behind the egress guard. Read from crates.io on 2026-12-19.

### AI on and off

With AI off, everything in this note works: routes, rotas, channels, digests and the morning brief are fixed logic over the journal. With AI on, the assistant may add the labelled paragraph to the morning brief, and nothing else in notification waits for a model.

### Agents

| Agents may | Agents may not |
| --- | --- |
| Read routes, rotas, who is on call, receipts and the notification timeline | Send a notification on their own (alarm note, decided) |
| Propose a route, rota or subscription change for a person to accept | Change routes, rotas, cover, responsibility, destinations, profiles or anyone’s preferences |
| Ask for a person’s attention through the proposals inbox, which notifies by that person’s subscription | Acknowledge, reply to a code, mute or pause an escalation |
| Write the labelled paragraph of a morning brief, where the site turned that on | Read contact details |

## Cases the tests must cover

Each row is a scenario test in the build issues, on the simulation bench with a fake mail relay and a fake webhook receiver.

| Scenario | Expected |
| --- | --- |
| Rota handoff at 18:00 while a step is due at 18:00:30 | The step resolves the new person; the journal names the rota and who was on call |
| Rota empty for the next shift | Medium Node alarm days ahead; at run time the step is skipped and the next step runs at once |
| Every recipient of a step in personal quiet hours | The step falls through to the next step at once; held items reach the digest |
| Critical at 03:00, on-call person has personal quiet hours | Told at once on two channels; quiet hours do not apply |
| Schedule behind class quiet hours has bad quality | Quiet hours do not apply; every step that could run does |
| High alarm clears before acknowledgement | Escalation stops; one “cleared” message to everyone told |
| Critical alarm clears before acknowledgement | Escalation runs on until acknowledged |
| Ownership passed to another person | Escalation neither restarts nor pauses |
| Alarm in commissioning | Only the job’s team is told, through the mark’s route override |
| Flood on: 200 alarms in 5 minutes | Each recipient gets one flood digest per 10 minutes; Critical singly; nothing lost from the journal |
| Forwarded email link opened by a stranger | A sign-in page; no information beyond the link’s own text; no receipt recorded |
| Delivery id of another person in the link | Ignored after sign-in; no “opened” for either person |
| Remote sign-in from the link without a second factor | Refused; the alarm is not acknowledged |
| Reply code from a different number, a reused code, or an expired code | Refused, journaled, escalation unchanged |
| Valid reply code on a Critical | Paused at most 15 minutes, once; never an acknowledgement |
| Provider profile host resolves to a private address, or redirects | Refused by the egress guard |
| Alarm name with a line break and a mail header in it | Header unchanged; the name appears in the body only |
| Mail relay down two days; person has the paging service in their plan | Email marked failed; paging webhook sent within 2 minutes, naming the person’s handle; workspace-only Node alarm |
| Paging service webhook answers 500 for an hour | Retries with backoff; failing after 5 in a row; each person falls back to their next channel; workspace-only Node alarm |
| Outbox store not writable | Planner stops at its cursor; Critical Node alarm; resumes with no gap and no duplicate delivery id |
| Node restarts with 3 escalation steps overdue | Each runs at once, one message per person, same delivery ids for anything already queued |
| Node clock steps back 1 hour | Due times measured on the boot clock; no step runs twice and none is skipped |
| Contact number never verified | Never used; the step journals “skipped, not verified” |
| 6th verification email in a day | Refused |
| Recipient’s language has no catalogue entry for a message | Site language used; pseudo-locale test catches the missing id in the gate |
| Agent calls any send, mute, pause or preference operation | Refused; not offered as a tool |

## Owner questions

One at a time, each with a recommendation.

| # | Question | Recommendation | Status | Answer |
| --- | --- | --- | --- | --- |
| 1 | Build on-call rotas into the node in the first release? | Yes, at v0.4: weekly handoff or a schedule, cover, a 7-day look-ahead alarm. A paging service stays reachable by webhook | Decided | Decided 2026-12-19: built in at v0.4, as recommended |
| 2 | May a reply code by SMS, chat or voice pause escalation, where nobody can reach the node from outside? | Yes, at v0.4: by outbound polling only, one 30-minute pause per occurrence (15 for Critical), never an acknowledgement | Open | Deferred 2026-12-19 (decide later): v0.4 ships without reply codes; providers are send-only; B11 is not cut |
| 3 | Build SMS, voice and chat in, or keep them behind a webhook? | Build them in at v0.4 as provider profiles: data files, the site’s own account, one pinned host each | Decided | Decided 2026-12-19: webhook only, not as recommended. SMS, voice and chat go through the site’s paging or messaging service; the webhook names the recipient and carries a short\_text field |
| 4 | How much alarm detail leaves the site by default? | Full form by email and webhook, short form by web push and in the webhook’s short\_text field, and a minimal form any site can choose per channel | Decided | Decided 2026-12-19: as recommended |
| 5 | Send the morning brief outside the workspace in the first release? | Yes, at v0.4, by email or push, chosen per person; the factual summary always, the AI paragraph only where AI is on | Decided | Decided 2026-12-19: as recommended |

## Gaps

| Id | Gap | Where it goes |
| --- | --- | --- |
| N1 | “Responsible for a place” is a new assignment of a person to a place; the site model and identity notes do not have it | Site model and identity, as an amendment |
| N2 | A local annunciator for Critical alarms when nothing can leave the site would need a write to equipment, which alarms may not make | Its own decision, after the first release |
| N3 | Off site, with no way in, a person can be told but cannot acknowledge; a reply code only pauses | Accepted for the open product; a site that wants more gives its people a VPN |
| N4 | A site with no paging or messaging service reaches people off site only by email and web push; no SMS or call comes from the node | Owner decision 2026-12-19 (webhook only); revisit if sites ask |
| N5 | Web push on a phone needs the node’s certificate trusted, egress to the browser makers’ push services, and, on some phones, the workspace installed to the home screen | Setup checklist and exposure statement |
| N6 | A contractor on a rota may have no account; identity has no contact-only person | Identity, as an amendment |
| N7 | Layered rotas, follow-the-sun, shift trading by request, and BACnet notifications out are not built | Later |
| N8 | Catalogues exist, but only English is written | Later, per demand |

## Open core

Everything in this note is open and works on one node with no cloud: routes, rotas, every channel through the site’s own accounts, digests, the morning brief, receipts and audit. Reserved for a paid portfolio service and not designed here: a hosted relay, and rotas or alarm consoles across sites.

## Build issues to cut after acceptance

| Id | Issue | Project | Milestone |
| --- | --- | --- | --- |
| B1 | Notification planner on the journal: cursor, escalation due times, subscriptions, the seam entries | Site services | v0.3 Command |
| B2 | Recipients: persons, roles, “responsible for”, route filters by place, equipment and priority | Site services | v0.3 Command |
| B3 | Per-recipient rendering: catalogues, full, short and minimal forms, short-form length, pseudo-locale test | Site services | v0.3 Command |
| B4 | Contact methods with verification, contact plans, personal quiet hours, mutes, the preferences page | Site services and Web workspace | v0.3 Command |
| B5 | Receipts, fallback by person and by step, the notification timeline read and “who was told” on the alarm page | Site services | v0.3 Command |
| B6 | Digests: held, flood, rate, subscription | Site services | v0.3 Command |
| B7 | Phone alarm page and remembered phone sessions | Web workspace and Node platform | v0.3 Command |
| B8 | On-call rotas: handoff rules, cover, look-ahead, “who is on call”, Now page line (question 1) | Site services | v0.4 |
| B9 | Not cut: SMS, voice and chat stay behind a webhook (question 3). The recipient handle and short\_text field are part of B5 | Site services | v0.4 |
| B10 | Web push: VAPID keys, device subscriptions, service worker | Site services and Web workspace | v0.4 |
| B11 | Reply codes and the escalation pause (question 2) | Site services | v0.4 |
| B12 | Morning brief delivery (question 5) | Site services | v0.4 |
| B13 | Notification scenarios on the simulation bench: the table above | Simulation bench | v0.4 |

Amendments with them: AIO-98 loses “no on-call rota” if question 1 is yes and points at B1 to B6; AIO-316 lists the notification channels and the integration events as its destinations; the alarm note gains this note’s seam; the exposure statement (AIO-268) lists notification hosts.

## Sources and what was checked

- Accepted Kelva design notes on the `development` branch, read on 2026-12-19: alarms and events, operator workspace, API and agent interface, configuration and identity, node lifecycle and security, AI-optional control.
- The threat model and the units, locale and time notes, 2026-12-19, and the operator’s day review.
- Linear AIO-98 and AIO-316, read on 2026-12-19.
- The [alarm handling](alarm-handling.md) note, section “The seam with notifications and escalation”, agreed 2026-12-19.
- crates.io, 2026-12-19: [lettre](https://crates.io/crates/lettre), [web-push-native](https://crates.io/crates/web-push-native), [fluent-bundle](https://crates.io/crates/fluent-bundle), [reqwest](https://crates.io/crates/reqwest).
- Not checked here, from working knowledge: the web push RFCs (8030, 8291, 8292), which phones need a home-screen install for web push, and any paging service’s webhook format.

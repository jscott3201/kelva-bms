# Kelva settings and rights design note (AIO-548)

Status: accepted by the owner on 2026-12-20, with all eight owner questions answered as recommended (see Owner decisions). Design only: nothing here is built. Tracked on AIO-548. It extends the configuration and identity note (AIO-17) and changes one of its decisions: site-defined roles move into the first release.

**Since acceptance.** The build lead's first review (2026-12-20) added the agent column to the rights register and the rights the landed notes name, made every change in a safety group an authority change, moved the time zone out of the label class, required both rights for a looser change, added typed refusals and cases 53 to 61, and marked the remote administration rules open until their note lands. Shelve Critical as a right of its own is a design-lead amendment of the same date. So is the rights register's milestone, `v0.4` with sign-in, amended in [api-agent-interface.md](api-agent-interface.md). The [agent experience note](agent-experience.md) (AIO-569, 2026-12-20) added the Connect own agent right for self-serve sponsored agents (its owner question 2), and confirmed that an agent never trips a stop switch, which removed `kelva_stop_agents` from the API note's tools.

**Amended after the cross-note pass (design lead, 2026-12-21; AIO-836, AIO-841, AIO-842, AIO-843).** A safety-group setting with no order declares "none" and every change to it is still an authority change. The rights register is the one place a right is defined: it gains Overwrite another writer, Shed demand, the five schedule rights, Mark history invalid, Engineering write and Open routing session, and the device actions of Toolbox write mode; the starter roles defer to it. Release channel, automatic get and apply, the update check and the update window are box settings; "local only" for remote update apply also refuses remote channel changes. Cases 82 to 84 join. Role grants with no earlier source are design-lead calls the owner may change: Overwrite another writer and Mark history invalid to Engineer and up, Shed demand to Operator and up; moving BMS ownership is an allow-list change, so it needs Administer access (AIO-907, 2026-12-22; it was the Publish right). Platform box settings change with the Platform group's own right, not Administer node.

**Amended by [certificate-tooling.md](certificate-tooling.md) (AIO-785), [sc-integration-hub.md](sc-integration-hub.md) (AIO-786) and [releases-and-channels.md](releases-and-channels.md) (AIO-273), owner, 2026-12-20.** Their settings join the groups table where its rows name them: certificate sources, ACME servers and the crypto profile in Certificates and cryptography; a hosted hub's caps and network number in Collection and its enrolments in Certificates and cryptography; the release channel and update choices in Platform as box settings (AIO-842). Cases 71 to 77 cover their remote rules (71 and 72 tooling, 73 and 74 releases, 75 to 77 the hub).

**Amended after the persona reviews (owner, 2026-12-21; AIO-551, AIO-720, AIO-908).** Three starter roles join. Security administrator reads the site, the audit trail and the node log, ends access and can stop agents, and never commands equipment. Owner reads the site and the audit trail but not the node log, ends outside access, exports site data and accepts the handover, and never engineers or commands. Analyst is for commissioning and analytics providers and energy managers: fault rules, cases and energy records, with no equipment writes. The register gains End access, End outside access, Accept handover and Export site configuration, and the stop switch right is split in two so that stopping agents can be held without stopping automation. It also gains the rights other notes used without declaring them: Case triage, Snooze a case until released, Fault work, Energy work, Commissioning records, Work items, Opt out of demand response, Edit floor plans and Share a view. The History and energy settings group is split in two, so that recording policy stays with the Engineer. Auditor is unchanged. Cases 85 to 111 and 127 to 164 join, and 165 to 172 for companies ([alarm-handling.md](alarm-handling.md), “Companies”); 112 to 126 cover standing remote access for outside parties (AIO-854). Once a site is owner-held, an outside party gets back what the owner's side ended only from an owner administrator, and no act can leave the site without one. Design-lead calls the owner may change: Security administrator and Owner do not connect their own agent and need a second factor by default; snoozing a case until released stays with the Engineer; End access needs no second person, works on every remote road and is open while writes through the site link are off; an outside party never accepts a handover; which roles hold Case triage, Fault work, Energy work, Commissioning records, Work items, Opt out of demand response and Share a view; an agent may export site configuration under a grant, without the `access` section; the Analyst changes the Energy settings group; and a handover asks for an owner administrator with a local sign-in and for the owner's confirmation of what an outside party made in the owner's name.

**Amended for company sign-in (owner, 2026-12-21; AIO-469, AIO-269, AIO-953).** A provider group may give a role that holds none of the rights the Administrator alone holds (“Rights a group never gives”), and a linked local password works only within 30 days of the last sign-in through the provider ([configuration-identity.md](configuration-identity.md), “Roles from a provider group”, “When a person is disabled at the provider”). On an owner-held site the last administrator who can sign in with a password alone is always an owner administrator, whoever acts, so the access of an outside party can always be ended. An act by an outside party must still leave an owner administrator who can sign in by any road. Cases 87, 129 to 132, 147, 153 and 159 follow. The Access and sessions group gains the provider sign-in limit. Cases 173 to 212 and 226 to 228 join. Design-lead calls the owner may change: a group row never carries the remote flag; an ended group role stays ended until it is given back by its own act; group roles end at the limit too, and the limit does not suspend a sponsored agent; its bounds of 1 to 90 days; only the person links their own account, and nobody unlinks their own; an account of the site's own never links to an outside party's provider, while an owner administrator may mark a person from the owner's provider as an outside party; the node asks the provider's directory for nothing, and a list over its bounds gives no role; an account is made at the first sign-in that matches a row, and a removed one is not made again; a site-defined role counts by the rights it holds, not its name; Back up, Tenant work and the settings groups the Administrator alone changes are on the list a group never gives; and the handover asks for an owner administrator with an unlinked account.

**Amended by [assistant-process.md](assistant-process.md) (AIO-779, owner, 2026-12-20).** Five settings join the register: assistant memory high and memory max (box, Supervision and resources, written into the assistant unit by the updater's `limits` act), run record space and age (box, Supervision and resources, changed with Administer node, handed to the assistant in each heartbeat answer), and "Allow plain HTTP to model endpoints on the site network" (site, AI and agents, off by default). Defaults and bounds are in that note.

**Amended by [logging.md](logging.md) (AIO-796, owner, 2026-12-20).** Log levels are operated site settings, `log.level.<category>`, scoped by site, network or device, and equipment, group Diagnostics; their safer direction is less detail, any level from debug to error is neutral for a category without personal fields, trace is looser, and for `auth`, `api` and every category with personal fields anything more detailed than info is looser, whether set as a level, a timed raise or a trigger's slice. `log.raise.max_duration` and `log.trigger.minutes` are operated site settings in the same group. The log store's age, size, daily share, system-journal threshold and flight-recorder size are box settings in Supervision and resources, each with a declared direction (a shorter age or a smaller store is looser, since it deletes evidence sooner). `auth` and `api` levels have a fixed floor of warn, and setting any category above warn while a destination carries it is looser. One scope kind joins for these settings, a trigger; a destination's own settings live with the destination in site configuration, not in the settings register. Defaults, bounds and safer directions are in that note's Settings table. Log destinations are site configuration, an authority change, not settings. Pausing a destination that carries warn and worse or the journal copy is a looser change. Read logs joins the rights register, and cases 78 to 81 join the acceptance cases.

**Amended by [remote-administration.md](remote-administration.md), question 2a (owner, 2026-12-21; AIO-854).** The Remote access group gains Standing remote access for outside parties (off; operated, at once) and the longest remote flag on an outside grant (90 days, 1 to 365). That note lists the acts it keeps for an owner administrator, refused to anyone else with `access_needs_owner_administrator` and from a remote session with `setting_remote_cannot_widen`. A publish that flags an outside grant while the setting is off is refused with `access_standing_remote_off`. Cases 112 to 126, in a table of their own after the main one, cover them.

## Summary

Every tunable value in the node comes from **one settings register**, declared once in code, with a shipped default, bounds, the direction that is safer, the scopes where it may be set and the settings group it belongs to. Every right comes from **one rights register** beside it. Cedar's schema, the roles, the workspace settings pages, the API's settings operations and the guide's settings reference are generated from the two registers.

The owner's stance (2026-12-20): tighter controls are fine, but most parts of the system need rich settings with sensible defaults, so integrators and administrators can do non-default work. The design keeps both:

1. **One settings register.** Each setting is declared once. The gate refuses a tunable written as a literal outside it.
2. **Scopes, most specific wins.** Shipped default, site, building or class or equipment (or network and device, or deployment), role, then person for personal preferences. Explain shows where a value comes from.
3. **Three homes.** The node settings file keeps only what the node needs before its store opens. Box settings and site settings live in the store, change while the node runs, and are journaled.
4. **Tighter controls are settings too.** An Administrator may narrow a setting's range for the site and lock it.
5. **Safer is easy, looser is authority.** Outside the safety groups, a change toward the safer side needs the group's right. A looser change, and every change in a safety group, needs the group's right and Administer access, a fresh sign-in and a written reason.
6. **Fixed floors are not settings.** A bound that keeps a fault from reaching equipment, or keeps "local" meaning local, is a constant the register shows and no one changes.

## Decisions this note respects

| Decision | What it means here |
| --- | --- |
| Four kinds of data; the store is the authority; configured and operated fields ([configuration-identity.md](configuration-identity.md)) | Settings are site configuration or box state in the store, each field configured or operated |
| Changes to grants, limits and the level table need Administer access and a fresh sign-in; narrowing authority applies first ([command-authority.md](command-authority.md)) | The safer-direction rule below is the same asymmetry, applied to every setting |
| Cedar is the permission engine; shipped refusals are forbid policies with reason codes; grants become permits built from typed fields (AIO-59, AIO-113) | Settings add resources, actions and shipped rules in the same form |
| Agents publish only label and additive changes (AIO-17 question 3) | Settings are neither. Every settings row in a publish is checked as a settings change, so an agent's label publishing never carries a setting, and neither does its start of a shadow run |
| Node settings, interface roles, recover and decommission stay console only (owner, 2026-12-20, AIO-177) | The node settings file keeps that rule; box settings in the store are a separate home |
| Remote administration: a change that widens remote reach is never made from a remote session; remote ranges and interface roles are never changed from one ([remote-administration.md](remote-administration.md), AIO-560) | A shipped rule below; that note's "Site settings" lists which settings widen remote reach |
| A second factor on every remote sign-in, whatever the role's setting ([threat-model.md](threat-model.md), L4) | A fixed floor, not a setting |
| Formats stay at revision 1 until 1.0 | The register and the `settings/` files of the site directory change in place until the first candidate of v0.12; then they freeze with the site directory under the layout number |

## What a setting declares

A setting is a typed value with a key, a default and rules, declared in a register in `kelva-base`. Each crate declares its own settings there, as it declares its id prefixes in the one prefix register.

| Field | Meaning | Example: shelve length |
| --- | --- | --- |
| Key | Stable dotted name, never reused | `alarms.shelve.length` |
| Type and unit | Duration, time of day, count, bytes, rate, ratio, choice, flag, list, range, text or file reference. A time of day is an hour and a minute in the site time zone, and declares “none” as its direction; on the day the clocks change, a time in the skipped hour counts at the first instant after it, and one in the repeated hour counts once, on its first pass. A list declares its maximum length; a text its maximum length and character class; a file reference names a file of the node’s file store by its attachment id and declares the one kind it takes; a choice, list or range declares its order where it has a safer direction | Duration |
| Default | The shipped value | 8 h |
| Bounds | The range a site may choose from. A value outside is refused with the reason, never clamped | 5 min to 7 d |
| Safer direction | Lower, higher, on, off, a declared order of choices, neutral, or none. “Neutral” says that neither way is safer; a setting in a safety group, one that widens remote reach, or one that is always an authority change never declares it. “None” means no order: every change counts as looser, and in a safety group it is an authority change (see Safer and looser changes) | Lower |
| Fixed floor | A limit no setting can pass, where one exists | None |
| Widens remote reach | Whether a change widens what can be done from outside the site: a change in the looser direction, or any change to a setting whose direction is none; set by the owning note. Such a change is never made from a remote session | No |
| Always an authority change | Whether every change of it is one although its group is no safety group; set by the owning note. The site time zone is the one such setting today | No |
| Narrower bounds of a part | For a box setting: the parts for which fewer values are allowed, each with its reason (“Narrower bounds for one part”) | None |
| Scopes | Where it may be set | Site, class, role |
| Personal | Whether a person may set it for themselves | No |
| Group | Its settings group, which names its Cedar action | Alarm operations |
| Configured or operated | Configured changes through a published revision; operated changes at once with an audit record | Operated |
| Takes effect | At once, next cycle, next start of a part, or node restart | At once, for new shelves |
| Owning note | The design note that explains it | Alarm handling |

From the register the build generates the JSON Schema of the `settings/` part of the site directory, the workspace settings pages, the API's settings operations, the guide's settings reference and the Cedar schema attributes. Each comes with the issue that needs it: the guide's reference with the register, and the schema with the export (AIO-682), which also settles which files `settings/` has, how a duration is written there and where a setting of a deployment stands. A gate check refuses a setting with no bounds, no owning note or no guide row, a list with no maximum length, and a setting that declares nothing in the Safer direction field; in a safety group "none" is a declaration (AIO-836).

**Units across the crate boundary.** `kelva-base` depends on no other node crate, so the register types the base kinds itself: duration, time of day, count, bytes, ratio and rate. A physical unit (a temperature limit, a pressure deadband) is named by its key in the unit register as text, and a test in `kelva-points` checks that every unit key in the settings register resolves.

**Keys and first declarations** (AIO-549). A box setting of the supervision note is `supervision.<subject>.<figure>`, such as `supervision.service.stall_limit`, and one of the runtime is `runtime.<figure>`. A key is never reused, so a pull request that adds one lists it for the design lead. A setting is declared by the issue that builds its reader, and none is declared that nothing reads. A type of value and a word for the direction come with the first setting that needs them: duration, count and text with the register. In v0.2 every value is its default, which a reader takes from the declaration. In v0.3 the node file can give a BACnet network or device its own limits, and AIO-550 builds the lookup for that. Which value holds in every other case (“Scopes, and which value wins”), the rules over several settings and the direction of a change come in v0.4 Serve (owner, 2026-12-26; AIO-1272), before the operations and storage. The site time zone is the exception: the node file and the head revision have it already, so its declaration comes with the register.

**Constants in code.** A duration, rate, count or size that a site might tune is read from the register. A constant may stay in code only if it is a protocol limit or a bound against hostile input, and it is then listed as a fixed floor: until box settings are stored in this note (“Tunables compiled in today”), and from AIO-553 on in the register, so that the guide shows it to somebody who looks for a setting. Declared beside the notes' own tables: the limits of unsent input and of the visit window ([operator-workspace.md](operator-workspace.md), “Unsent input on a phone”, “My visit”), the 2 minutes a failed feedback step stays open, the 30 seconds that make a reading late, the 35 seconds a witness's answer counts for, the 30 seconds before a paused run resumes, and the 12 hours after which a run left open ends ([engineering-commissioning.md](engineering-commissioning.md)), and the file store's bounds ([file-store.md](file-store.md), “Constants and settings”).

## Scopes, and which value wins

A setting may be set at the scopes it declares. The most specific value wins:

1. Shipped default.
2. Site.
3. Building or space, then equipment class, then one piece of equipment. Collection settings use network, then device; runtime settings use the deployment.
4. Role, for settings that differ by role, such as override ceilings and second factor.
5. Person or workstation, only for personal preferences: units, locale, clock format, subscriptions, the audible cue, the monthly site summary by email, which only the person can turn on ([notifications-escalation.md](notifications-escalation.md)), and the landing page, any page the person may use ([operator-workspace.md](operator-workspace.md), “Which page a person lands on”). The landing page is the one preference somebody else may set, once and only where the person has made none: the form that gives a role sets it.

Box settings are apart from these scopes. They have two of their own: the node, and one named part of it, such as one service, by the name that the journal gives it (`api`, `event_recorder`). The order is shipped default, node, part. A setting declares box scopes or site scopes, never both (AIO-549).

**Narrower bounds for one part** (design lead, 2026-12-26, AIO-549). A declaration can name parts for which its bounds are tighter or some choices are missing, each with its reason. The API is one: its back-off ceiling is 60 s at most and its restart rule is always “always”. The recorder is another: its stall limit is at least 18 s. A narrowing can only make the bounds tighter, and the default lies inside every one of them. A value set for that part outside them is refused with `setting_out_of_bounds` and the part's own bounds. A value set for the whole node reaches only the parts whose bounds it fits. Any other part keeps its own value, or its default, never a clamped one, and both the answer to the change and Explain name it with the reason.

**Rules over several settings** (AIO-1272). Two rules hold for the values in effect at the node and at each part:

- The first back-off is not above the ceiling.
- A service that keeps failing is parked: restart count × (stall limit + 3 s) + (restart count − 1) × the back-off ceiling is less than the window.

Without the second rule, 20 restarts in 10 minutes would let a service that fails at once start about 1,400 times a day, because the waits alone last longer than the window. Every wait counts as the ceiling, because earlier failures may have made the back-off long already, those at the store too, which count for no limit ([supervision-recovery.md](supervision-recovery.md)). The 3 s are one look of the supervisor each for the end, the next start and its result. The defaults need 219 s of the 600. With the other figures at their defaults, 20 restarts need a window of more than 30 minutes. The rule covers a service that fails at once or hangs after each start. It does not cover one that works for a while before each failure. The rule is still enough while that work is shorter than the time it leaves over, shared out among the restarts: with the defaults (600 − 219) ÷ 3, so 127 s. With values close to the limit next to nothing is left over, and a second or two of work can be enough for the restarts to go on for ever. Nor does it cover a start that is slow itself, or a failure at the store. The API and the log writer are never parked; for them the rule makes sure that their alarm can be raised.

A change that breaks a rule anywhere is refused whole with `setting_rule_broken`, which names the rule, the part, and the settings with their values, and nothing of it is taken. Example: one part has a first back-off of 30 s of its own, and somebody sets the ceiling of the whole node to 10 s. The change is judged by what would be stored after it, resolved as below: it is refused when that passes over one of its own values, or a value that held before at the same place. A value for the whole node that does not fit the narrower bounds of a part is not passed over in this sense: the change is taken, and the answer names the part. So two settings changed together are judged as one, taking a value away is a change too, and no change is taken that then has no effect. An older stored value that is in the way is named, so that the same change can take it away. A change can also bring an older stored value into effect again. The answer names each one, and the change is looser when one of them is.

**A stored value that does not hold any more,** because a new build has other defaults or bounds, counts as not set. (A site range or a lock does not simply lapse in this way: “Site ranges and locks” says what holds then.) A part then has the node's value if that fits it, and otherwise the default. The node is resolved first, then each part, and the rules are asked in the order above. A rule that breaks at the node takes away the values that the node has for the settings of that rule. At a part it takes away the part's own values for them, and where the rule still breaks, that part has their defaults. This goes on until no rule breaks, and the defaults break none. The stored values stay as they are, Explain says why, and from AIO-553 a node alarm names the setting and the part.

The value in effect can then be looser than the stored one: a warming limit of 1 minute becomes 5 when a new build begins at 2. The answer and the alarm say so. A setting can declare that it has no fallback. The site time zone is the one that does, because UTC in its place would move every schedule: a start with a zone that the node does not know is refused.

**Explain** answers "why is this the value here": the effective value, the scope it came from, the default, any site range or lock, and the journal record of the last change. People and agents use the same read operation.

## Three homes

| Home | Holds | Changes | In export and bundle |
| --- | --- | --- | --- |
| Node settings file (`/etc/kelva/node.json`) | What is needed before the store opens: data directory, listeners and ports, interface roles, certificate paths, trusted proxies, and the log level, which is needed before the store opens | On the box, through `kelva-node --check`, at restart; console only | Bundle only, as a reference copy |
| Box settings, in the store | Per-node tuning and platform choices: update, channel, backup schedule and bundle retention (Platform group), supervision figures, runtime sizes, the API overload limit, parser child limits, scan threads | Live, through the API, with the Change settings right of their group: Administer node for the Supervision and resources group, the Platform group's own for update, channel, backup schedule and bundle retention. Both are safety groups, so each change also needs Administer access, a fresh sign-in and a reason. Journaled | Bundle only. They are box state, outside site revisions, so the site directory and its `settings` section never hold them |
| Site settings, in the store | Every other setting, at site and narrower scopes, and personal preferences | Configured ones through a published revision; operated ones at once | Both, as `settings/` in the site directory |

A systemd figure the unit itself reads (`WatchdogSec`, the restart delay, `MemoryHigh`, `MemoryMax`) is a box setting whose wanted value the node records; the node runs sandboxed and cannot write its own unit, so the node updater writes the drop-in, checking the bounds again, before the next restart. It takes effect at that restart, and the settings page says so. The hardware watchdog is an install-time setting the node only shows ([`supervision-recovery.md`](supervision-recovery.md), "Settings"). A restore onto other hardware lists the box settings for a person to keep or reset instead of applying them, because runtime sizes and memory limits belong to the box.

## Site ranges and locks

An Administrator may tighten the rules for a site without code (owner question 6):

- **Site range.** Narrow a setting's bounds for the site, such as shelve length at most 24 hours. Narrower scopes then choose inside it.
- **Lock.** Fix the site value so no narrower scope, role or person overrides it, such as units of display for a site that reports in SI only.

Every change of a range or a lock is an authority change, adding one included: it needs the group's right and Administer access, a fresh sign-in and a reason. It decides for every narrower scope and every person, and it can put aside a safer value that a narrower scope has. Removing one, or widening a site range, is a looser change as well. For a setting that is marked as widening remote reach, every change of a range or a lock counts as one that widens it, whichever way it goes, because it can put aside a safer value. So none is made from a remote session.

**When a range or a lock meets other values** (design lead, 2026-12-27, AIO-556).

| What happens | What holds then |
| --- | --- |
| A new range leaves out a value of a narrower scope or a person | That value stays stored and counts as not set. The next wider scope that has a value inside the range decides. The answer names each such value |
| A new range leaves out the value of the site, or the shipped default while the site has none | Refused with `setting_outside_site_range`, unless the same change sets a value of the site inside the range. So is taking that value away later |
| A new lock | It stores the value that it fixes as the value of the site, also when that was the shipped default. This value holds everywhere, and every narrower one counts as not set. The answer names them |
| A range or a lock is removed | The stored values count again, the one that the lock had stored for the site among them. The answer names each one, as for any older value that comes into effect again |
| An update narrows the shipped bounds, and part of the range is still inside them | That part is the range |
| An update leaves the value of the site, or the shipped default while the site has none, outside the range | The value inside the range that is nearest to it holds for the site. Narrower scopes go on as before |
| An update leaves nothing of the range, or puts the value of a lock outside the bounds | The bound that is nearest to the range or to the locked value holds everywhere, and no narrower scope overrides it |

A list of choices has no “nearest”. There the safest choice that the range and the build still have takes its place, by the direction of the register, and for a neutral setting the first in the order of the register. In the last two rows a node alarm names the setting until an Administrator sets it anew, and Explain says why. An update changes nothing that is stored. So it never lifts a lock, and a value outside a range holds only where the new build can run with none inside it.

## Safer and looser changes

The node works out the direction of every change from the register, never from the caller (owner question 3).

**Safety groups.** In Command and safety, Device actions, Access and sessions, Remote access, AI and agents, Supervision and resources, Certificates and cryptography, and Platform, every change is an authority change, whichever way it moves, except those that the configuration note lists as reachability ([configuration-identity.md](configuration-identity.md), “Change classes”). These wait for a confirmation and keep the bar of the group: Administer access, a fresh sign-in and a reason. A setting there with no order, such as a port, a network number, what a restricted start stops, a certificate source or a crypto profile name, declares "none": each change still has that bar, and its owning note says whether that change widens remote reach (AIO-836).

**Elsewhere.** A setting that is marked “always an authority change”, as the site time zone is, has the class Authority in every direction. Any other setting with an order (lower, higher, on, off, or a declared order of choices or list entries) is safer or looser by that order. A choice, list or range with no declared order counts as looser in every change, so only display settings, collection read settings and log levels within their order ([logging.md](logging.md)) are neutral. The first two declare “neutral”, and a log level declares which part of its order is.

| Change | Class (configuration note) | Who |
| --- | --- | --- |
| A personal preference | Operated, own row | The person; the form that gives a role may set the landing page once, where the person has made none |
| A display setting that is neutral (units of display, locale, clock format) | Label | The group's right |
| A collection setting that is neutral (poll class, report target) | Read behaviour | The group's right |
| Toward the safer side | Applied first and at once, like any narrowing of authority | The group's right. A change in a safety group is in the next row |
| Away from the safer side, any change in a safety group, any change of a site range or a lock | Authority, or Reachability where a row below says so: a fresh sign-in and a written reason | Both the group's Change settings right and Administer access |
| The site time zone | Authority, because it moves every schedule; the plan lists each schedule, calendar and window it shifts, the update window and the backup schedule among them | Administrator |
| Identity providers | Adding one, removing one, and its mark: Authority, at once. The settings of one that is there: Reachability, with the confirm window ([configuration-identity.md](configuration-identity.md), "The confirm window") | Administrator. On an owner-held site, a provider marked as the site's own, its group rows included, is added, changed or removed only by an owner administrator |
| Remote address ranges | Authority, at once, so that no undo makes a remote session local again | Administrator, and on an owner-held site only an owner administrator; never from a remote session ([remote-administration.md](remote-administration.md)) |

Listeners and interface roles are in the node settings file, so they are console only and never a store setting. The host firewall profile follows the interfaces and is shown only.

## Settings groups and who changes them

Each group has one Cedar action and one Change settings right. Owner question 4 set who holds each:

| Group | Holds settings such as | Change settings right held by |
| --- | --- | --- |
| Display and locale | Units of display, locale, clock, first day of week, time zone, energy totals unit, fiscal year; the firm’s name (field text, at most 120 characters) and logo (a file reference) on findings reports, none by default ([fault-detection.md](fault-detection.md)) | Administrator for the site; each person for their own, except the firm’s name and logo, which only an Administrator sets. The site time zone is an authority change |
| Collection | Poll classes, request budgets, sizes and rates, timeouts, misses before offline, inventory limits, subscription sizes, lost time limit, event information poll; a hosted BACnet/SC network's client cap, handshake cap, broadcast budget, absent-peer alarm delay and network number ([sc-integration-hub.md](sc-integration-hub.md)) | Engineer. Raising a hosted hub's cap or budget also needs Administer access, and its network number is Administrator's |
| Runtime and sequences | Warming limit, continuation limit, frame continuity tolerance, settling time, input gate reactions, schedule hold limit, the soak period after a promotion (7 days by default, 1 to 90; longer is safer; [sequence-deployment.md](sequence-deployment.md)), the proving time of a unit in a roll out (5 minutes by default, 1 minute to 24 hours; longer is safer; [engineering-workflows.md](engineering-workflows.md)), the closed-loop bench waiver | Engineer, per deployment through its revision |
| Alarm philosophy | Priority bands, classes and acknowledgement rules, chatter, metric targets, which fault severities post alarms, who notifies for mirrored alarms | Engineer |
| Alarm operations | Shelve, maintenance, out of use and commissioning lengths and ceilings | Engineer |
| Notifications | Routes and steps, repeats, rate limits, detail form per channel, quiet hours, role default subscriptions (none of which reach a security notice), the site switch for the monthly site summary by email (on by default; on is the looser side) | Engineer. Destinations and profiles are not settings: Administer access with a fresh sign-in, and writing a secret for one also needs Manage secrets ([notifications-escalation.md](notifications-escalation.md)) |
| Faults | Trial length, severity overrides, which cases post alarms | Engineer |
| History | Recording policy, retention rules, interval edge tolerance, the rate sampling bound | Engineer |
| Energy | Degree-day bases, month close delay, remainder and bill tolerance, blended rates, emissions basis, the hold and warm-up of the high-use check. Choosing a factor set is an act of Energy work, not a setting ([metering-energy-emissions.md](metering-energy-emissions.md)) | Engineer and Analyst |
| Commissioning | Test values, strokes at once, feedback judgement; the sensor check's tolerance per class, with its floor for a percentage (safer direction: smaller; at most twice the shipped default; [engineering-commissioning.md](engineering-commissioning.md), “Sensor checks”) | Engineer |
| Diagnostics | Capture bounds, counters promoted to health points; log levels per category and scope, timed raises, flight-recorder triggers ([logging.md](logging.md)). Trace on any category, anything above info on `auth`, `api` or a category with personal fields (as a level, a raise or a trigger), a raise scoped to a person's requests and a raise over 24 hours are looser changes. The log store's limits are box settings in Supervision and resources. Log destinations are site configuration, not settings: Administrator, as an authority change | Engineer |
| Command and safety | Override defaults and ceilings, review dates, agent refusal threshold, behaviour on loss, safe values, node-held ranges, Emergency priority, commands per minute; the limits of after-hours requests ([after-hours-requests.md](after-hours-requests.md)), the report rates, the emergency number and the air quality limits of [occupant-services.md](occupant-services.md) | Administrator |
| Device actions | Each device action, and engineering writes, enabled per network or device, and per device only at a site with a BMS. All off by default | Administrator |
| Access and sessions | Session limits, the provider sign-in limit on linked passwords and group roles (`access.provider.sign_in_limit`, 30 days, 1 to 90; shorter is safer, and a longer one widens remote reach; [configuration-identity.md](configuration-identity.md)), fresh sign-in window, lockout, second factor per role, outside-party grant end, second person to publish, agent publishing, audit retention, how long a comfort call keeps the caller's words | Administrator |
| Remote access | The remote administration settings; the site link's bulk rate cap (25% of the measured path by default, [site-link.md](site-link.md)) | Administrator |
| Supervision and resources | The supervision note's box settings; the file store's size limit ([file-store.md](file-store.md)); the processor budget of the scan threads ([runtime-host.md](runtime-host.md), “Processor budget”); the cap on instances read live and the size of a replay run ([graph-views.md](graph-views.md), “Limits”); the limit of history's copy in memory ([histories.md](histories.md), “Hot store”) | Administrator: Administer node is this group's Change settings right |
| Certificates and cryptography | Key exchange policy per surface, an SNMP network's version and its legacy algorithms ([snmp-driver.md](snmp-driver.md)), TLS 1.2 on the listener, BACnet/SC hub name check, hub key pins and authentication policy, the enrolments of a hosted BACnet/SC hub (Device UUID, VMACs, leaf digests, routed networks; [sc-integration-hub.md](sc-integration-hub.md)), renewal lead time, expiry alarm thresholds, longest outside certificate life ([certificates-and-keys.md](certificates-and-keys.md)); the certificate source per purpose, ACME servers and their identifiers, the crypto profile name, the hand-renewed choice and ACME's renewal fallback ([certificate-tooling.md](certificate-tooling.md)). Floors: no plain HTTP on the node's own listeners and clients (the assistant's site-network model endpoint is the one named exception), nothing below TLS 1.2, TLS 1.2 with AEAD suites only, bundles only to a hybrid recipient, no ML-KEM without an elliptic-curve half outside a BACnet/SC network on the standard's post-quantum profile, no hub name check off without a key pin, no `ml-dsa-required` without `hybrid-required` | Administrator |
| Platform | Box settings, changed with this group's own Change settings right, not Administer node: update check and window, release channel, backup schedule and bundle retention ([configuration-identity.md](configuration-identity.md)), get automatically, apply automatically in the window (at most security patch releases of the running minor version; [releases-and-channels.md](releases-and-channels.md)). The chain head leaves the box by a log destination's journal copy or the heartbeat, each set where it lives ([threat-model.md](threat-model.md), F10). The host firewall profile is shown only | Administrator |
| AI and agents | AI on or off per site, role and capability; self-serve sponsored agents (on or off); the Front desk level (2 by default, at most 2) ([agent-experience.md](agent-experience.md)); open proposals per agent (10 by default, 1 to 50), the longest life of a proposed act (24 hours by default, 1 to 24 hours) and of a proposed edit (7 days by default, 1 to 7 days), a lower number being the safer side of each; shadow runs that agents started, at once (4 by default, 0 to 20; lower is safer; [agent-tools.md](agent-tools.md)); the watching agent, one standalone agent or none (none by default, the safer side), the hours for its rounds (07:00 to 16:00 by default; they may run past midnight or be the whole day), and the messages the assistant may cause for each person in 24 hours (3 by default, 0 to 10; lower is safer; [assistant-and-operator.md](assistant-and-operator.md)) | Administrator |
| Integration | Allowed browser origins, the read-only Haystack and Brick view (one setting for both, off by default; turning it on is a looser change and widens remote reach, AIO-531), demand response programs and reports, the Load Control object, the rate limits of the SNMP notification listener, whose switch and port are in the node settings file ([snmp-driver.md](snmp-driver.md)) | Administrator |

A looser change in any group, every change in a safety group, and every change of a site range or a lock needs Administer access as well as the group's right, so an Engineer tunes collection, alarms, faults, history, energy and commissioning daily toward the safer side without holding Administrator, and an Administrator keeps everything that loosens safety, access or the node.

## The rights register

Every right the notes name is declared once, with the roles that hold it, whether an agent may ever hold it, and whether it is granted by name only. Cedar's action groups, the built-in roles, site-defined roles and the authorization matrix (AIO-410) are generated from it. "Never" in the agent column is a shipped forbid rule: no grant, role or sponsor gives that right to an agent.

| Right | Allows | Held by role | Agent may hold |
| --- | --- | --- | --- |
| Read | Read points, model, alarms, history, settings and their explanation; export history and reports the person may read ([histories.md](histories.md)) | Every built-in role | Under a grant |
| Export site configuration | Export the site directory as text: references to secrets, never a secret. A backup bundle is Back up, not this | Engineer and up; Owner | Under a grant, without the `access` section: who holds which right never leaves through an agent ([threat-model.md](threat-model.md), G5) |
| Write, with a level ceiling | Claim a point | Operator and up, ceiling per role | Under a grant, at its autonomy level and bounds ([command-authority.md](command-authority.md)) |
| Invoke | Operator actions | Operator and up | Under a grant |
| Trip Stop agents | Trip the Stop agents switch; end agent runs, the shadow runs that agents started and nobody has taken over, made live or promoted; for that it publishes this one change and nothing else ([agent-tools.md](agent-tools.md)) | Operator and up; Security administrator ([command-authority.md](command-authority.md)) | Never |
| Trip Stop automation | Trip the Stop automation switch; stop a roll out ([engineering-workflows.md](engineering-workflows.md)) | Operator and up ([command-authority.md](command-authority.md)) | Never |
| Acknowledge and ownership | Acknowledge; pass to, take over and hand over occurrences; put away an assistant's remark and remove a look-again ([assistant-and-operator.md](assistant-and-operator.md)) | Operator and up ([alarm-handling.md](alarm-handling.md)) | Never: agents note and propose ([alarms-events.md](alarms-events.md), question 7) |
| Operate alarms | Shelve and set maintenance, within the site's bounds | Operator and up | Never |
| Out of service | Take an alarm out of service, with a reason and a review date | Operator and up; its own right so a site role can leave it out ([alarms-events.md](alarms-events.md)) | Never |
| Tune alarm limits | Change an alarm rule's limits, delays and deadbands, live, with a reason | Operator and up ([alarm-handling.md](alarm-handling.md)) | Never; an agent proposes the edit |
| Overwrite another writer | Overwrite another writer’s slot or an outside value, audited; never a slot a field schedule holds ([command-authority.md](command-authority.md)) | Engineer and up | Never |
| Shed demand | Start or end a shed by hand, at a level, for a time ([demand-response.md](demand-response.md)) | Operator and up | Never; an agent proposes |
| Schedules: View; Edit one-off changes; Edit events and calendars; Edit weekly; Manage | As [schedules-calendars.md](schedules-calendars.md), “Rights”, defines each | View: Viewer and up. One-off changes: Operator and up. Events and calendars, Edit weekly: Engineer and up. Manage: Engineer and up | One-off changes under a grant, inside the schedule's limits; the rest never, an agent proposes |
| Read logic | Live internal values of a program or fault rule, case snapshots and point lineage ([graph-views.md](graph-views.md)) | Viewer and up | Under a grant |
| Run replay; Force in replay | Replay a program, fault rule or draft over a window of history; force inputs inside that run, which reach nothing outside it ([graph-views.md](graph-views.md)) | Engineer and up; Run replay also Analyst | Under a grant, inside its budgets |
| Edit layout | Save a program's positions, frames, notes and folds ([graph-views.md](graph-views.md)) | Engineer and up | Under a grant, as a label change |
| Case triage | Acknowledge, snooze to a date, dismiss and close fault cases, each with its reason, and issue a findings report on a place the right covers ([fault-detection.md](fault-detection.md)). An act that would end an active Critical alarm the case posted also needs Shelve Critical | Operator and up; Analyst | Under a grant, to acknowledge, snooze or dismiss a case of severity 3 or 4 that holds no posted alarm. The severity is the one in force, after any site override or escalation. It never closes a case and never issues a findings report |
| Snooze a case until released | Snooze a case with a review date in place of an end date ([fault-detection.md](fault-detection.md), owner question 5) | Engineer and up | Never |
| Fault work | Bind a fault rule's inputs, record a gate, an installation fact or a waiver, start and stop a trial, tune a rule inside its bounds, label an episode, make a fault rule live, pause or retire one, start a chosen set in trial, and export and import the fault rule choices of a file pack. It publishes only fault rule deployments and their bindings, and a fault rule never commands equipment ([fault-detection.md](fault-detection.md)) | Engineer and up; Analyst | Never. It starts a trial of its own draft under Shadow own draft (next row). An agent drafts a fault rule under Edit drafts, replays under Run replay, proposes enabling a rule or a set of them and a retune, and leaves a note on the case for the rest ([fault-detection.md](fault-detection.md), “Agents”; [agent-tools.md](agent-tools.md), “Not for agents”) |
| Shadow own draft | Start a shadow run of a fault rule or a routine whose draft the holder wrote, within the limits on runs and only while agent publishing is on, and end it while it is still the holder's; never make it live or promote it ([agent-tools.md](agent-tools.md), “Shadow runs of its own drafts”; owner, 2026-12-24, AIO-157) | No role: a person starts one with Fault work, or with Publish for a routine. An Administrator who holds both at every place of the grant gives it, though no person holds it | Under a grant, at level 4; a sponsor needs Fault work or Publish there |
| Commissioning records | Create and change a commissioning job and its test plan, record a stage waiver, accept a finding as it is, put it off or take “stops sign-off” from it, record a trend review, sign a piece of equipment off, and mark equipment “in commissioning” or end that mark ([engineering-commissioning.md](engineering-commissioning.md)) | Engineer and up | Never |
| Commissioning findings | Open a finding, claim its fix, open it again, and record the inspection of one that another person claimed where no test exists for it ([engineering-workflows.md](engineering-workflows.md), “Commissioning findings”) | Technician and up | Under a grant, only to open one and add a note; the rest never |
| Work items | Raise, send, assign and move a work item, and claim the fix of a case ([alarm-handling.md](alarm-handling.md), [fault-detection.md](fault-detection.md)) | Operator and up; Analyst. A maintenance system's application, under its grant | A draft under a grant; the rest never |
| Comfort calls | Log a comfort call, read its caller text, notes and occupant reference, add a note, set a follow-up, resolve one or a group and open it again ([occupant-services.md](occupant-services.md)) | Operator and up | A note under a grant; it reads calls without the caller text, the notes and the reference. The rest never |
| Read space summary | The `spaces.summary` read and nothing else ([occupant-services.md](occupant-services.md)) | Every built-in role that holds Read; a tenant app, under its grant | Under a grant |
| Energy work | Accept a meter fact, choose a factor set, seal a month or revise it as a new revision with a reason, import interval or bill data, set, change or clear a meter's high-use limit and name the schedules its check follows, with a reason ([metering-energy-emissions.md](metering-energy-emissions.md)); after v0.12, create, lock, adjust, revise or end a savings study, accept or withdraw an import, and accept a join ([energy-baselines.md](energy-baselines.md)) | Engineer and up; Analyst | Never; an agent drafts meter facts and proposes a high-use limit, a study or an adjustment |
| Opt out of demand response | Opt an event, a group or the site out, with a reason and an end time, and end an opt out early ([demand-response.md](demand-response.md)) | Operator and up | Never |
| Edit floor plans | Upload a floor plan and place its markers ([operator-workspace.md](operator-workspace.md)) | Engineer and up | Never |
| Add a nameplate photo | Add a photo of a unit's nameplate ([file-store.md](file-store.md)) | Technician and up | Never |
| Equipment documents | Add, replace and attach to further units a manual, a drawing or another document on equipment ([file-store.md](file-store.md)) | Engineer and up | Never |
| Remove an attached file | Remove a photo, document or other file that somebody else added, before a sign-off covers it, with a reason and a fresh sign-in; a controller file, whoever added it, needs the right that reads it as well ([file-store.md](file-store.md), “Removing a file”, “Controller files”) | Engineer and up | Never |
| Remove signed evidence | Remove an attached file that a sign-off or an issued handover package covers, with a reason and a fresh sign-in. Only an owner administrator uses it: refused to an outside party, whatever their role (`access_needs_owner_administrator`; owner, 2026-12-21, AIO-979), and to an owner administrator who is not vouched for (`access_not_vouched_for`; [configuration-identity.md](configuration-identity.md), “Outside parties and handover”) | Administrator | Never |
| Share a view | Share a saved view with the site ([operator-workspace.md](operator-workspace.md)) | Operator and up | Never |
| Mark history invalid | Mark a span of a series invalid with a reason; samples are never edited ([histories.md](histories.md)) | Engineer and up | Never; an agent proposes |
| Engineering write | Toolbox write mode: writes of any writable property except those a device action owns (such as a Recipient_List, a schedule's or calendar's entries, BBMD and foreign-device tables, routing tables), object create and delete, File object reads and writes ([remote-administration.md](remote-administration.md)). The right alone changes no device: engineering writes are off until an Administrator enables them for the network or device, and at a site with a BMS for that one device (the Device actions settings group; AIO-895) | Engineer and up | Never |
| Read tenant records | Tenant names and references, tenancies, meter shares and after-hours use records, in the reader's scope ([site-model.md](site-model.md), "Tenants"). A record that covers several spaces needs all of them in scope. Refused to an application that holds Invoke on an occupant request type, since a grant names spaces and a new tenant's app would read the last tenant's evenings; a tenant app reads the status of its own requests | Administrator; Analyst; Auditor, Security administrator and Owner, which hold Read audit; a facility operator by a grant that names it. On an owner-held site an outside party holds it only where an owner administrator's grant names it, as for a billing firm | Never; a billing system's application principal may hold it |
| Tenant work | Create, name, rename and retire a tenant; save and import tenancies and meter shares; assign or change the tenant on an after-hours record; confirm or decline a correction; name, on a one-off change or a request sent by staff, a tenant that does not hold the space ([schedules-calendars.md](schedules-calendars.md), "After-hours use records"). It moves hours between tenants, so Operator, Technician and Engineer do not carry it. Erasing a tenant's name also needs Administer access and a fresh sign-in | Administrator; on an owner-held site that is an owner administrator, and an outside party only where one grants it by name. From `v0.11.2` a site-defined role may carry it, for a property manager | Never |
| Open routing session | Open, extend or close a BACnet routing session ([remote-administration.md](remote-administration.md)) | Engineer and up | Never |
| Shelve Critical | Shelve, include in maintenance, or end an active Critical alarm by any act | No built-in role; granted to a person by name | Never |
| Diagnose | Passive toolbox tools, traces, probes | Technician and up | Under a grant ([troubleshooting-toolbox.md](troubleshooting-toolbox.md)) |
| Capture | Start a frame capture, a survey or a device scan ([device-onboarding.md](device-onboarding.md)) | Technician and up | Never: surveys, scans and captures need a person; an agent proposes a plan |
| Test write and commissioning | Test writes, stroke runs, checkout, sensor checks (recorded from a local session only) | Technician and up | Never |
| Set configured value | Set the relinquish default of a virtual array, or mark it shared or fixed, as the configured value act; also needs Write on the point ([command-authority.md](command-authority.md), AIO-293, AIO-780) | Engineer and up | Never: an agent proposes |
| Each device action | Time sync, reinitialize, communication control, acknowledge on controller, field schedule write, BBMD and foreign-device table edits, device backup, device restore, routing-table edits on site routers, the node's alarm recipient entry | None by default; one right each | Never ([threat-model.md](threat-model.md), W9) |
| Edit drafts, Publish | Draft and publish configuration, binding and deployment work, accepting a device, confirming a changed one or one that is back ([driver-binding.md](driver-binding.md)) and enabling points included. For a person, Fault work alone is enough to draft and publish a fault rule | Engineer and up | Edit drafts under a grant, a fault rule's draft included; Publish of a draft of its own label and additive changes only, at level 4, never a settings row; never confirming a device; never confirming or undoing a reachability change |
| Accept, Promote | Accept a class, a site type, a unit value or a clause that an agent drafted; answer a check on a drawing; promote a sequence deployment, or a list of them one at a time ([engineering-workflows.md](engineering-workflows.md)). Making a fault rule live is Fault work, and accepting a meter fact is Energy work | Engineer and up | Never |
| Engineer alarms | Alarm rules and testing a rule. Classes and routes are settings of the Alarm philosophy and Notifications groups, changed with those groups' Change settings right | Engineer and up | Never; an agent proposes |
| Change settings, one per group | That group's settings, toward the safer side, or of a setting that is neutral. Every other change also needs Administer access, and so do every change in a safety group and every change of a site range or a lock | As the groups table says | Never; an agent drafts |
| Administer node | The Supervision and resources group's Change settings right (box settings); restart, park and unpark a part (the API and the log writer may be restarted, never parked or stopped); restart the node (`node.restart`). Every change of a box setting also needs Administer access, a fresh sign-in and a reason, since the group is a safety group. `node.restart` needs a fresh sign-in; restarting, parking or unparking one part does not ask for one | Administrator | Never |
| Connect own agent | Make one sponsored agent for oneself at Observe, 30 days at most, without the remote flag ([agent-experience.md](agent-experience.md), owner question 2) | Viewer, Analyst, Operator, Technician, Engineer and Administrator, while AI is on for the site; never Auditor, which stays read-only (owner, 2026-12-21, AIO-841), nor Security administrator or Owner, which read the audit trail too (design-lead call). The AI and agents group's self-serve setting turns it off for the whole site | Never |
| Administer access | Blanking a passage in a savings study's words ([energy-baselines.md](energy-baselines.md)); people, agents, roles, grants, paired readers (off-site copies and sample feeds, [site-link.md](site-link.md)), limits, the allow list, the level table; occupant request types and the point lists accepted for them ([after-hours-requests.md](after-hours-requests.md)); notification destinations and profiles, the security contact ([notifications-escalation.md](notifications-escalation.md), “Security notices”), log destinations, the archive target (an authority change, [histories.md](histories.md)), the confirmation that the sheet of an earlier recovery key is still held, and a fetch from the archive target over its limit for the year; writing a secret for any of them also needs Manage secrets; reset a stop switch; site ranges and locks; the second right on every looser setting change and on every change in a safety group. Each with a fresh sign-in | Administrator | Never ([api-agent-interface.md](api-agent-interface.md): people only) |
| End access | Cut access and never give it: disable a person, an agent, an application or a service, end a session or an access window, revoke a token, end a grant, take the remote flag off a grant, end a provider group row, end one person's group role. “Ending access” below has its limits | Administrator; Security administrator | Never |
| End outside access | The same acts, on an outside party's people, agents, applications, services, sessions, windows and grants, and on the group rows of an outside party's provider, only | Administrator; Security administrator; Owner | Never |
| Accept handover | Accept the handover package for the owner ([engineering-commissioning.md](engineering-commissioning.md)). Refused to an outside party, whatever their role | Administrator; Owner | Never |
| Back up; Read audit | As the configuration note defines. A person reads the report of their own visits without Read audit (AIO-298) | Administrator; Read audit also Auditor, Security administrator and Owner | Read audit under a grant, and never through a Front desk agent, whoever asks; Back up never |
| Read logs | Read the node log without personal fields; `auth` records and personal fields also need Read audit and otherwise come back as ids ([logging.md](logging.md)) | Technician and up; Security administrator | Under a grant; an application principal may hold it to pull logs |
| Restore and update; Manage secrets | As the configuration note defines | Administrator | Never |
| Manage certificates | Signing requests, installing certificates, trust anchors, the signing batch, ACME servers (add, remove, renew now, account key rotation) and each purpose's source, trusted key digests (`kd_`), the web push key rotation, and the console rotations of the data key, recovery key, node authority and node signing key ([certificates-and-keys.md](certificates-and-keys.md)). Adding a trust anchor or a trusted key digest is a looser change, refused from a remote session | Administrator | Never |
| Emergency level; Until released | As the command authority note defines | By name only, to a person | Never |

**Rights a group never gives** (owner, 2026-12-21, AIO-953). A role that comes from a provider group holds none of the rights whose “Held by role” is the Administrator alone. The list is worked out from the register, never kept by hand, so a right added later is on it by itself. Today it is Administer access, Administer node, Manage certificates, Manage secrets, Restore and update, Back up, Tenant work, Remove signed evidence, and Change settings for each group that the groups table gives to the Administrator alone. That includes the site's values of Display and locale; a person's own preferences there are not that right, so somebody whose role comes from a group still sets theirs. By-name rights are in no role, so no group gives them either. The publish check, the shipped forbid rule and the solver proof read the same list ([configuration-identity.md](configuration-identity.md), “Roles from a provider group”; `access_not_by_group`).

**Shelve Critical is a right of its own** in no built-in role, granted to a named person. The alarm handling note names this right; this note makes it a by-name right in no role, so a site-defined role cannot carry it (design-lead amendment, 2026-12-20).

**The Accept right covers every decision on a fact of the site model:** accepting, rejecting and retiring a class, an owner, a meaning, a relation, a space or a unit, whoever proposed it, except a meter fact, which is Energy work ([site-model.md](site-model.md), “What becomes of a fact”; design lead, 2026-12-27, AIO-709).

**Proposals.** Where the agent column says never, an agent may still raise a proposal (AIO-158) that a person with the right approves, unless [agent-tools.md](agent-tools.md), “Not for agents”, gives the act no proposal: the allow list (a handover of equipment from the BMS is the one change of it that may be proposed; AIO-907), the level table, stop switches, access, secrets, certificates, device actions, test writes and occupant requests among them. For an operated setting the proposal names key, scope, value and reason, and the approving person's rights decide. One proposal is accepted without a press: a notice that an agent adds for the person it works for, where that person has allowed it in their own preferences ([agent-tools.md](agent-tools.md), “A notice for the person it works for”; owner, 2026-12-24, AIO-157).

**Ending access** (owner, 2026-12-21, AIO-551). Whoever watches over access must be able to cut it at once without being able to give it, or to command equipment. So End access only reduces:

- It takes effect on the next request, like every disable: sessions end, and the agents a disabled person sponsors are suspended.
- Turning a person, agent, application, service or grant back on needs Administer access. So does opening a window or making a token.
- Disabling a principal takes the remote flag off its grants in the same store transaction, so nothing is left to restore; turning it back on never sets the flag, and neither does a rollback, an older draft or an apply ([configuration-identity.md](configuration-identity.md), “Rollback” and “The steps”). Where there was a flag to take off, the disable publishes that change as a revision of the `access` section, as taking a flag off alone does.
- **What the owner's side ended stays ended.** On an owner-held site ([configuration-identity.md](configuration-identity.md), “Outside parties and handover”), once a person marked as the site's own has ended an outside party's access, only an owner administrator gives it back (`access_needs_owner_administrator`). Giving it back means any road to it: enabling the principal, a new, renewed or widened grant, a new token, a new access window, a group role given back, a removed account made again, or a new or widened group row of a provider one of whose rows they ended. A restore is not such a road, nor is a return or a rollback of an update: each leaves that access ended and keeps who ended it, but where the newer store cannot be read ([node-updater.md](node-updater.md), “Ended access stays ended”): then remote access is closed for everybody, and an owner administrator goes through the list of all that is live. The undoing of a change that nobody confirmed is no such road either, because an act that ends access never waits for a confirmation ([configuration-identity.md](configuration-identity.md), “The confirm window”). This lasts until an owner administrator does one of them, whoever ends the access again in between. An end that the owner's side brought forward on an outside party's grant counts in the same way from the moment it is set: only an owner administrator moves it later again, before that day and after it. What an outside party ended, an outside Administrator may turn back on. Two acts do not count as ending access here: ending a session alone, since the person may sign in again, and taking only the remote flag off, since the person keeps the grant; who may set that flag again is in [remote-administration.md](remote-administration.md). Who ended an access and for whose side is kept in the store for good, whatever is pruned from the journal ([configuration-identity.md](configuration-identity.md), “Acts that only take authority away”).
- The node cannot tell that a new account is the same person under another name. So on an owner-held site each account an outside party makes, or that is made through its provider, is a security notice (AIO-971), and an owner who wants a firm out ends its Administrators and its provider's group rows too.
- **The last Administrator stays.** After the act, at least one person with a local password that works and no link to an identity provider must still hold a live Administrator grant over the whole site; otherwise it is refused (`access_last_administrator`). On an owner-held site that person must be an owner administrator, and the refusal is `access_last_owner_administrator`, whoever acts. There an act by an outside party must also leave an owner administrator who can sign in by any road, a provider included, so an owner whose administrators all use the provider keeps them ([configuration-identity.md](configuration-identity.md), “Outside parties and handover”). An outside party's account counts in neither, so ending it is not refused, even where it is the only other local sign-in. The test looks at what would be left, not at which grant is ended, so a Viewer grant beside the Administrator grant changes nothing; an act that takes nobody who counts in a test is not refused by that test. The check runs in memory, one act at a time, and counts a person as gone as soon as another act or publish is about to take them away ([configuration-identity.md](configuration-identity.md), “Acts that only take authority away”). It holds for every road to the same result: a disable, a reset of the sign-in, an ended grant, End outside access, a change of role, a link to a provider and a publish of the `access` section. A restore is judged by the updater instead, on the two stores. Going back to the build before is different: a rollback goes on after a warning, and an automatic return goes on ([node-updater.md](node-updater.md), “Ended access stays ended”). A grant that runs out on its own date is not an act and is not refused; the node warns from 14 days before (proposed) when that would leave nobody who counts.
- Each use needs a fresh sign-in and a reason, and is an audit record. It works from every remote session, the site link with its writes off included, since lowering access is never blocked by the road; a remote use needs a second factor in the last 5 minutes ([remote-administration.md](remote-administration.md), “The remote ceiling”). It needs no second person.
- Ending a grant or a group row, or taking a grant's remote flag off, publishes a revision of the `access` section that holds that one change. It counts before it is published, whatever holds the publish up, and the ended row is taken out ([configuration-identity.md](configuration-identity.md), “Acts that only take authority away”). An end that moves to a day still to come is an ordinary change and needs Administer access. The right publishes nothing else. It is published also while an update is on its way, when nothing else is ([node-updater.md](node-updater.md), “Ending access while an update is on its way”).
- It writes nothing to equipment. Claims of a principal it ends follow [command-authority.md](command-authority.md), “By failure”: overrides run to their end and are listed for review, leases lapse. Occupant requests an app made keep their times and are listed; only a person with Invoke on operator actions may end them ([after-hours-requests.md](after-hours-requests.md); owner, 2026-12-21, AIO-159).
- From v0.9 each use is a security notice, folded when there are many, so cutting many people off is seen at the time and not only in the audit trail ([notifications-escalation.md](notifications-escalation.md), “Security notices”; AIO-971).

**End outside access** is the same act where the subject is an outside party: a person marked so, a person from an outside identity provider, an agent such a person sponsors, or an application, service or standalone agent marked so ([configuration-identity.md](configuration-identity.md), “Outside parties and handover”, which also says who an owner administrator is and when a site is owner-held).

## Site-defined roles

The built-in roles still ship. From `v0.11.2`, before the first release, a site may also define roles (owner question 7, changing the timing of AIO-17 question 9):

- A site-defined role is a named set of rights from the register, built as a Cedar action group. It is a row with an id of its own (`rl_`), and a grant names that id. The built-in roles come with the build and are not rows ([configuration-identity.md](configuration-identity.md), “Built-in roles”).
- Its name is a label for people and decides nothing. So that nobody is misled by it, the name has at most 60 characters, none outside the field-text class of `kelva-base` and none that cannot be seen, with single spaces between words and none at either end. It is refused when it looks like the code of a built-in role, its name in English or in any language that ships, or the name of another role on the site: the comparison ignores case and uses Unicode's rule for characters that look alike (UTS #39). The rule on names runs only when a draft adds or renames a role, and at the publish of that draft. It never runs at a start, a preflight or a restore, so a later build with a new role or a newer Unicode table refuses nothing that was accepted; its preflight lists the clash. Every screen and every explanation says whether a role is built in or the site's own (design lead, 2026-12-22).
- It never holds a by-name right (Emergency level, Until released, Shelve Critical). A publish-time check refuses a role that names one.
- A role assigned to an agent never holds a right whose agent column says never; the same check refuses it.
- It is never wider than Administrator, and nobody creates or edits a role wider than their own rights. A right that an edit adds widens every grant that names the role, so it is judged at the place of each of them ([configuration-identity.md](configuration-identity.md), “The steps”).
- Editing a role you hold counts as a grant to yourself and is refused; another Administrator publishes it.
- A role is part of the `access` section: an authority change, published by a person with Administer access and a fresh sign-in.

## How settings meet Cedar

Settings use Cedar the way grants do: typed rows become entities and policies built from their fields, never policy text.

- **Schema.** A resource type `Setting` whose parent is a `SettingGroup`, under the site tree, so a grant can scope to a group and to a building or class. A personal preference is a resource owned by the person.
- **Actions.** One action per group (`settings.change.collection` and so on) inside an action group "Change settings". The operations are list, explain and change; the action `settings.read` covers list and explain and sits in Read. Supervision and resources box settings and parts operations sit in "Administer node"; Platform box settings stay under `settings.change.platform`.
- **Context the node computes.** Before the engine is asked, Rust reads the register and works out the change's direction (safer, looser, neutral), whether it changes a site range or a lock, and whether it widens remote reach. That joins the context beside origin, freshness and second factor.
- **Shape and bounds first, in Rust.** Before Cedar, the node refuses with a typed code: a key the register does not hold (`setting_unknown`), a value of the wrong type or unit, or a list longer than its maximum (`setting_wrong_type`), a scope the setting does not declare (`setting_scope_not_allowed`), an attempt to change a fixed floor (`setting_fixed_floor`), a value outside the register's bounds (`setting_out_of_bounds`), one that breaks a rule over several settings (`setting_rule_broken`), outside a site range (`setting_outside_site_range`), under a lock (`setting_locked`), a setting that changes how people reach the node while the confirm window is not built yet (`setting_needs_confirm_window`, until v0.7), or a value whose declared precondition on live state does not hold, such as a BACnet/SC network moved to `hybrid-required` while its hub still negotiates classically (`setting_precondition_unmet`; [certificates-and-keys.md](certificates-and-keys.md)). A profile, a plan or a site directory holding one unknown key is refused whole, never applied in part.
- **Shipped forbid rules.** A looser change, any change in a safety group, and any change of a site range or a lock needs the group's right and Administer access, a fresh sign-in and a reason (`setting_loosen_needs_admin`). A change the register marks as widening remote reach is refused from a remote session (`setting_remote_cannot_widen`); for such a setting that holds for every change of a site range or a lock too. Any owning note sets the mark, as [remote-administration.md](remote-administration.md) does for the Remote access group and [certificates-and-keys.md](certificates-and-keys.md) does for every looser change in Certificates and cryptography. The same rule and code cover an act that is not a setting when its owning note marks it as widening remote reach: adding a trust anchor (`kelva certs trust add`, a key-register act) is marked so by the certificates note and is refused remotely with `setting_remote_cannot_widen`, as case 66 shows. Other looser changes follow the rule above. A remote range changed from a remote session is refused as a fixed floor (`setting_fixed_floor`). The release channel and automatic apply follow the remote update apply rule of [remote-administration.md](remote-administration.md) ([releases-and-channels.md](releases-and-channels.md)): from a remote session only an owner administrator with a fresh second factor changes them, or an outside Administrator inside an access window where the site's remote update apply setting allows it, and while that setting is local only no one moves the channel toward candidate or turns get or apply automatically on (case 84); anyone else is refused (`setting_remote_update_not_allowed`). Moving back to stable or turning automatic off is a tightening and is allowed. An agent may not change a setting (`setting_agent`, owner question 5). A person changes their own preferences and nobody else's (`setting_not_yours`), with one exception: the landing page, set once, where they have made none, by the form that gives the role. An act that its owning note keeps for an owner administrator is refused to anyone else, an outside Administrator included, whatever rights they hold (`access_needs_owner_administrator`).
- **Settings the shipped rules read.** Which origins count as local, second factor per role, agent publishing, second person per section: attributes of the site and role entities, rebuilt at each publish. A setting that must bite on the next request, such as agent publishing switched off, is given with each request like the stop switches.
- **Proofs.** The solver proofs extend to two more safety rules: no grant set lets a looser change, any change in a safety group, or any change of a site range or a lock pass without Administer access and freshness, and no grant set lets an agent change a setting. From v0.17 a third joins: no set of group rows and roles lets a group give a right on the list of “Rights a group never gives”.

### Acceptance cases

These extend the cases of the configuration note and belong to the acceptance set of the permission check (AIO-113).

| # | Principal | Request | Context | Expected |
| --- | --- | --- | --- | --- |
| 41 | Engineer | Shorten a network's poll interval | Inside the register's bounds | Allow |
| 42 | Engineer | Raise the network request rate above the default | Looser | Refuse: `setting_loosen_needs_admin` |
| 43 | Administrator | Raise the request rate | Fresh sign-in, reason given | Allow |
| 44 | Engineer | Set shelve length to 3 days | Site range is at most 24 h | Refuse: outside site range |
| 45 | Operator | Set their own units to US customary | Personal preference | Allow |
| 46 | Operator | Change the site units of display | No Display right | Refuse: right |
| 47 | Person | Set their own clock format | Locked by the site | Refuse: locked |
| 48 | Administrator | Declare a new remote address range | Remote session | Refuse: `setting_fixed_floor` (remote ranges are never changed from a remote session) |
| 49 | Agent | Change any setting | Holds every grant its sponsor holds | Refuse: agent |
| 50 | Administrator | Raise a service's restart limit to 20 in 35 min | Fresh sign-in, reason given | Allow, journaled with old and new value |
| 51 | Administrator | Turn off restricted start | Fresh sign-in | Refuse: `setting_fixed_floor` |
| 52 | Engineer | Add a history delete rule | Looser | Refuse: `setting_loosen_needs_admin` |
| 53 | Administrator | Lower the commands-per-minute limit | Safer, but in the Command and safety group; no fresh sign-in | Refuse: a safety group change is an authority change |
| 54 | Administrator | Change the site time zone | Fresh sign-in, reason; plan lists the shifted schedules | Allow, as an authority change |
| 55 | Engineer | Set `collection.poll.intervall` | Key not in the register | Refuse: `setting_unknown` |
| 56 | Engineer | Set a poll interval to "fast" | Duration expected | Refuse: `setting_wrong_type` |
| 57 | Person | Set their own request rate | Not a personal setting | Refuse: `setting_scope_not_allowed` |
| 58 | Administrator | Publish a site role that holds Shelve Critical | By-name right | Refuse at publish |
| 59 | Administrator | Assign an agent a site role that holds Operate alarms | Agent column says never | Refuse at publish |
| 60 | Administrator | Add Restore and update to a role they hold | Self-grant | Refuse: another Administrator publishes |
| 61 | Agent | Publish a label change that also carries a settings row | Agent label publishing on | Refuse: `setting_agent` |
| 62 | Administrator | Turn on TLS 1.2 on the listener | Fresh sign-in, reason; site network | Allow, as a reachability change with the confirm window (from v0.7, AIO-470; refused as `setting_needs_confirm_window` before) |
| 63 | Engineer | Set an SC network to `hybrid-required` | Certificates and cryptography is Administrator's group | Refuse: right |
| 64 | Administrator | Set an SC network to `hybrid-required` | The hub's latest session report shows a classical key exchange | Refuse: `setting_precondition_unmet` |
| 65 | Administrator | Set an SC network to `ml-dsa-required` | The network is `prefer-hybrid` | Refuse: `setting_fixed_floor` |
| 66 | Administrator | Add a trust anchor or a trusted key digest (`kd_`) | Remote session, fresh second factor | Refuse: `setting_remote_cannot_widen` (adding either is marked as widening remote reach) |
| 67 | Administrator | Import a signing batch reply whose issuers are all trusted | Remote session, fresh second factor | Allow |
| 68 | Administrator | Import a reply that brings a new issuing CA | Remote session | Install held: the new issuer needs a local trust add |
| 69 | Agent | Request a signing request or read a private key | Any grant | Refuse: Manage certificates is never held by an agent; no right reads a private key |
| 70 | Administrator | Turn on BACnet routing sessions | Remote session, fresh sign-in, reason given | Refuse: `setting_remote_cannot_widen` |
| 71 | Administrator | Add an ACME server for the listener | Remote session, fresh second factor | Refuse: `setting_remote_cannot_widen` (adding an ACME server adds trust; [certificate-tooling.md](certificate-tooling.md)) |
| 72 | Administrator | Remove the ACME server the listener uses, before another source is confirmed | Any origin | Refuse: `certificate_source_in_use` |
| 73 | Outside Administrator | Change the release channel to candidate | Remote session, fresh second factor, no access window | Refuse: `setting_remote_update_not_allowed` |
| 74 | An owner administrator | Turn on automatic apply of security patches | Remote session, fresh second factor, reason given | Allow, as an authority change |
| 75 | Administrator | Add an enrolment, a leaf digest or a routed network to a hosted SC network | Remote session | Refuse: `setting_remote_cannot_widen` ([sc-integration-hub.md](sc-integration-hub.md)) |
| 76 | Administrator | Remove an enrolment from a hosted SC network | Remote session, fresh sign-in, reason given | Allow; the hub restarts and the removed peer is refused |
| 77 | Administrator | Raise a hosted hub's caps or change its network number | Remote session | Refuse: `setting_remote_cannot_widen` |
| 78 | Engineer | Set `log.level.auth` to debug | Diagnostics group right, no Administer | Refuse: right (looser change, [logging.md](logging.md)) |
| 79 | Engineer | Set `log.level.drivers.bacnet` to debug for one network | Diagnostics group right | Allow, journaled |
| 80 | Engineer | Add `auth.signin` to a trigger's slice | Diagnostics group right, no Administer | Refuse: right (looser change) |
| 81 | Engineer | Pause a log destination that carries the journal copy | Diagnostics group right, no Administer | Refuse: right; an Administrator's pause sends a last record and raises a Low alarm |
| 82 | Administrator | Pair a site link | A remote session on any road | Refuse: `setting_remote_cannot_widen`; pairing adds a road in, so it is local only ([site-link.md](site-link.md)) |
| 83 | Administrator | Set a hosted BACnet/SC network to `hybrid-required` | An enrolled peer's latest session shows a classical key exchange | Refuse: `setting_precondition_unmet` ([sc-integration-hub.md](sc-integration-hub.md)) |
| 84 | An owner administrator | Change the release channel to candidate, or turn on get or apply automatically | Remote session, fresh second factor; Remote update apply is local only | Refuse: `setting_remote_update_not_allowed` ([releases-and-channels.md](releases-and-channels.md), AIO-842) |
| 85 | Security administrator | Disable an integrator's person who has a session open | Fresh sign-in, reason given | Allow; the next request on that session is refused and the agents they sponsor are suspended |
| 86 | Security administrator | Enable the person they disabled | Fresh sign-in | Refuse: right |
| 87 | Security administrator | Disable the last local Administrator who can sign in | The site is not owner-held; fresh sign-in, reason given | Refuse: `access_last_administrator` |
| 88 | Security administrator | End a session | Signed in 40 minutes ago | Refuse: fresh sign-in required |
| 89 | Security administrator | Write a point, or trip Stop automation | Any | Refuse: right |
| 90 | Security administrator | Trip Stop agents, then reset it | Fresh sign-in | Allow the trip; refuse the reset: right |
| 91 | Security administrator | End a grant early; then move its end later | Fresh sign-in, reason given | Allow the first; refuse the second: right |
| 92 | Owner | End an outside party's access window | Fresh sign-in, reason given | Allow |
| 93 | Owner | Disable one of the site's own staff | Fresh sign-in, reason given | Refuse: right |
| 94 | Owner | Export the site directory | Signed in | Allow; the export names secrets by reference only |
| 95 | Owner | Download a backup bundle | Fresh sign-in | Refuse: right |
| 96 | Administrator, outside party | Accept the handover package | Fresh sign-in | Refuse: outside party |
| 97 | Agent | End any session | Sponsor holds End access | Refuse: agent |
| 98 | Analyst, outside party | Make a fault rule live | Gate recorded, trial finished, grant inside its dates | Allow |
| 99 | Analyst | Write a point, add a schedule change, or promote a sequence | Any | Refuse: right |
| 100 | Analyst | Publish a draft that rebinds a fault rule and changes a poll class | The draft holds more than fault rule work | Refuse: right |
| 101 | Analyst | Revise a sealed month | Reason given | Allow, as a new revision |
| 102 | Analyst | Change the recording policy of a series | Any | Refuse: right |
| 103 | Operator | Make a fault rule live | Any | Refuse: right |
| 104 | Agent | Dismiss a case of severity 4 that holds no posted alarm | Case triage under a grant, reason given | Allow |
| 105 | Agent | Dismiss a case of severity 2, or close any case | Case triage under a grant | Refuse: agent |
| 106 | Agent | Make a fault rule live | Sponsor holds Fault work | Refuse: agent |
| 107 | Owner | Take the remote flag off an outside party's grant | Fresh sign-in, reason given | Allow; that person's remote session is refused at its next request |
| 108 | Administrator, outside party | Turn on again a colleague whose access an Owner ended | The site is owner-held | Refuse: `access_needs_owner_administrator` |
| 109 | An owner administrator | Turn on again an outside person whose grant carried the remote flag | Fresh sign-in, reason given | Allow; the grant comes back without the flag |
| 110 | Administrator, outside party | Make an account marked as the site's own | The site is owner-held | Refuse: `access_needs_owner_administrator` |
| 111 | Administrator, outside party | Make the owner's first administrator account | The site is not owner-held yet | Allow, with an audit record |
| 127 | Agent | Dismiss or snooze a case of severity 3 that holds a posted alarm | Case triage under a grant, reason given | Refuse: agent; it may propose the act |
| 128 | Agent | Dismiss a case whose card says severity 3 | The site override makes it severity 2 | Refuse: agent |
| 129 | Security administrator | End the Administrator grant of the last local Administrator, who also holds a Viewer grant | The site is not owner-held; fresh sign-in, reason given | Refuse: `access_last_administrator` |
| 130 | Two Security administrators | Each end one of the last two local Administrators at the same moment | The site is not owner-held; fresh sign-in, reason given | Allow one; refuse the other: `access_last_administrator` |
| 131 | Owner | End the access of an outside party who is the last local Administrator | The site is not owner-held; fresh sign-in, reason given | Refuse: `access_last_administrator` |
| 132 | Administrator | Publish a draft of the `access` section that leaves no local Administrator | The site is not owner-held; fresh sign-in, reason given | Refuse at publish: `access_last_administrator` |
| 133 | Security administrator | End a session | Road `site-link`, writes through the link off, second factor 2 minutes ago, reason given | Allow |
| 134 | Security administrator | End a session | Any remote road, second factor 20 minutes ago | Refuse: fresh second factor required |
| 135 | Operator or Analyst | Dismiss, snooze or close a case whose posted Critical alarm is active | Reason given, no Shelve Critical | Refuse: right |
| 136 | Administrator, outside party | Change their own mark to the site's own | Any | Refuse: nobody changes their own mark |
| 137 | Administrator, outside party | Change a colleague's mark to the site's own | The site is not owner-held yet | Refuse: `access_needs_owner_administrator` |
| 138 | Owner | End an outside party's service or application | Fresh sign-in, reason given | Allow; its next request is refused |
| 139 | Agent | Export the site directory | Export site configuration under a grant | Allow, without the `access` section, and the export says it was left out |
| 140 | Analyst | Sign a piece of equipment off, or mark it “in commissioning” | Any | Refuse: right |
| 141 | Analyst | Claim the fix of a case, with a note | Any | Allow; the re-test decides |
| 142 | Agent | Claim the fix of a case, or send a work item | Any grant | Refuse: agent |
| 143 | Auditor, Security administrator or Owner | Connect their own agent | AI is on for the site | Refuse: right |
| 144 | Administrator, outside party | Disable the only owner administrator, end or lower their grant, or publish an `access` draft that does | The site is owner-held; fresh sign-in, reason given | Refuse: `access_last_owner_administrator` |
| 145 | Two Administrators, outside party | Each disable one of the last two owner administrators at the same moment | The site is owner-held | Allow one; refuse the other: `access_last_owner_administrator` |
| 146 | Administrator, outside party | Make an account marked as the site's own | The only owner administrator is locked out after failed sign-ins | Refuse: `access_needs_owner_administrator` |
| 147 | Administrator, outside party | The same request | The site is owner-held, and the only owner administrator's grant ended on its date | Refuse: `access_needs_owner_administrator`; the site stays owner-held |
| 148 | Administrator, outside party | Give a new grant, token or window to a colleague whose grant an Owner ended, or move the end of another grant of theirs later | The site is owner-held | Refuse each: `access_needs_owner_administrator` |
| 149 | An owner administrator | The same request | Fresh sign-in, reason given | Allow |
| 150 | Administrator, outside party | Turn on again a colleague whom an outside party disabled | The owner's side had ended nothing of theirs | Allow, without the remote flag |
| 151 | Administrator, outside party | Reset the password of an Owner, or give Administrator to an Operator marked as the site's own | The site is owner-held | Refuse each: `access_needs_owner_administrator` |
| 152 | Administrator, outside party | Restore a bundle made before the site was owner-held | Local session, fresh sign-in | Refuse: `access_last_owner_administrator` |
| 153 | Security administrator marked as the site's own | Disable the only owner administrator | An outside Administrator remains; fresh sign-in, reason given | Refuse: `access_last_owner_administrator` |
| 154 | A person at the console | Make a new administrator marked as the site's own with `kelva-node recover` | The site is owner-held and has no owner administrator | Allow, with an audit record and an alarm |
| 155 | Owner | Disable an outside person whose grant carries the remote flag | Fresh sign-in, reason given | Allow; the flag is off in the same transaction |
| 156 | Administrator, outside party | Remove, repoint or change the identity provider marked as the site's own | The site is owner-held; its only owner administrator signs in through that provider | Refuse: `access_needs_owner_administrator` |
| 157 | Administrator, outside party | Add an identity provider marked as the site's own, or mark an existing one so | The site is owner-held | Refuse: `access_needs_owner_administrator` |
| 158 | Administrator, outside party | Change or remove the identity provider marked as an outside party's | Fresh sign-in | Allow; a change of its settings waits for the confirmation, a removal counts at once |
| 159 | An owner administrator | Remove the identity provider marked as the site's own | Fresh sign-in; an owner administrator with an unlinked account remains | Allow, at once; a power cut in the next 10 minutes does not bring it back |
| 160 | Administrator, outside party | Restore, on the same box, a bundle made after the site was owner-held and before an Owner ended a colleague's access | Local session, fresh sign-in | Allow; the colleague's access stays ended |
| 161 | Administrator, outside party | Confirm an account marked as the site's own that an outside party made | The site is owner-held | Refuse: `access_needs_owner_administrator` |
| 162 | An owner administrator | The same request | Fresh sign-in | Allow; the account leaves the list, and the record names who confirmed it |
| 163 | No one; the date passes | The only owner administrator's grant reaches its end date | The site is owner-held | The grant ends; the node has warned from 14 days before, and the Security page shows that the site has no owner administrator |
| 164 | Agent | Draft a fault rule, then publish it | Edit drafts under a grant | Allow the draft; refuse the publish: agent |
| 165 | Administrator, outside party | Set their own company, or that of an application they made | Any | Refuse each: `access_own_company` |
| 166 | Administrator, outside party | Give a colleague the company Site staff | The site is not owner-held yet | Refuse: `access_needs_owner_administrator` |
| 167 | Administrator, outside party | Give a colleague Site staff or a competitor's company, or change a company already set | The site is owner-held; its only owner administrator may be locked out or disabled | Refuse each: `access_needs_owner_administrator` |
| 168 | Administrator, outside party | Give a colleague who has no company their own company | The site is owner-held; fresh sign-in | Allow |
| 169 | Administrator, outside party | Rename, erase or retire another company's record | The site is owner-held | Refuse each: `access_needs_owner_administrator` |
| 170 | Administrator, outside party | Confirm or end a company set before the site was owner-held | The site is owner-held | Refuse: `access_needs_owner_administrator` |
| 171 | An owner administrator | Confirm a company set before the site was owner-held | Fresh sign-in | Allow; it leaves the list, and the record names who confirmed it |
| 172 | An owner administrator | End a company set before the site was owner-held | Fresh sign-in | Allow; the person has no company and reads no company's times from the next read, their access is unchanged, and the record names who ended it |
| 173 | Administrator | Map a provider group to Administrator, or to a site-defined role that holds Administer access | Fresh sign-in | Refuse at publish: `access_not_by_group` |
| 174 | Administrator | Map a group of the provider marked as the site's own to Operator on one building | Fresh sign-in; the site is not owner-held, or the person is an owner administrator | Allow, as an authority change |
| 175 | Administrator, outside party | Add, change or remove a group row of the provider marked as the site's own | The site is owner-held | Refuse: `access_needs_owner_administrator` |
| 176 | Administrator | Publish a group row for an outside party's provider with no end date | Fresh sign-in | Refuse at publish |
| 177 | Person | Sign in through the provider with a token that lists no groups, or says there were too many | Their only role came from a group | Refuse: no role; the reason says which of the two it was, and shows no group id |
| 178 | Person | Sign in through the provider | Their group was removed at the provider since the last sign-in; another role was given by hand | Allow with the role given by hand only |
| 179 | Person | Use a role that came from a group from a remote session | No grant of their own carries the remote flag, and no access window is open | Refuse: not remote |
| 180 | Outside person | Sign in with a mapped group | An Owner ended their access | Refuse; only an owner administrator gives it back |
| 181 | Person | Sign in with a mapped group | A Security administrator ended that group role of theirs yesterday | Allow without that role, until someone with Administer access gives it back |
| 182 | Person | Sign in with a linked local password | Last provider sign-in 31 days ago | Refuse: sign in through the provider |
| 183 | Administrator | Sign in with a local account that has no link | Provider unreachable for 60 days | Allow |
| 184 | The last unlinked local Administrator | Link their own account to the provider | The site is not owner-held; fresh sign-in | Refuse: `access_last_administrator` |
| 185 | Person | Unlink their own account from the provider | Any | Refuse: another Administrator does it |
| 186 | Administrator, outside party | Unlink the account of an Owner | The site is owner-held | Refuse: `access_needs_owner_administrator` |
| 187 | Administrator | Publish an edit that gives a site-defined role Administer access or Manage certificates | A group row already names that role | Refuse at publish: `access_not_by_group` |
| 188 | Administrator | Import a site directory that adds such a role and a row that names it together | Fresh sign-in | Refuse whole: `access_not_by_group` |
| 189 | Administrator | Map a provider group to a site-defined role that holds Manage secrets, Back up or Tenant work | Fresh sign-in | Refuse at publish: `access_not_by_group` |
| 190 | Person | Install a certificate | Holds Operator from a group, and Administrator by a grant of their own | Allow, by their own grant |
| 191 | Person | Sign in with a token that holds 257 groups, an id of 257 bytes, an id with a bidirectional mark, or a distributed claim | One of the ids names a row; a role was given by hand | Allow with the role given by hand only; the audit record says there were too many and holds no id |
| 192 | Person | Sign in with an id that equals a row's label, or that names a row of another provider | No other role | Refuse: no role |
| 193 | Administrator, outside party | Link an owner administrator's account to a subject at their own firm's provider | A second owner administrator is unlinked | Refuse: `access_not_yours` |
| 194 | Person of the site's own | Link their own account to an outside party's provider | Fresh sign-in | Refuse: `access_provider_mark` |
| 195 | Person | Link their own account to a provider with the same mark | Fresh local sign-in, and a sign-in through the provider in the same step; another unlinked administrator remains | Allow, with an audit record |
| 196 | Administrator | Change a provider's mark, or a person's, while a linked account would keep the other mark | Fresh sign-in | Refuse: `access_provider_mark` |
| 197 | Person new to the node | Sign in with a group whose row an Owner ended | The outside party's other access was ended too | Refuse: no role; no account is made |
| 198 | Administrator, outside party | Add or widen a row of their own firm's provider | The site is owner-held; an Owner ended one of that provider's rows | Refuse: `access_needs_owner_administrator` |
| 199 | An owner administrator | The same request, with an end date | Fresh sign-in, reason given | Allow |
| 200 | Outside person | Sign in with a mapped group | Their account was removed last week | Refuse; no account is made again |
| 201 | Person | The next request of an open session, by a group role | The row was removed a second ago | Refuse: right |
| 202 | Outside person | The next request of an open session, by a group role | The row's end date passed a second ago | Refuse: grant expired |
| 203 | Person | Sign in through the provider | Their group role was ended; the row was then removed and added again, or another row gives the same role over part of that scope | Allow without that role |
| 204 | Person | Sign in with a local password | An Administrator made the account for the provider, and a password was set with an invite code; the person never signed in through the provider | Refuse: sign in through the provider |
| 205 | Person | Sign in with a linked local password | The provider was removed 10 days ago; last sign-in through it 12 days ago | Allow, until the limit |
| 206 | Person | Sign in with a linked local password | Last provider sign-in 31 days ago; the clock was then set back 40 days | Refuse: sign in through the provider |
| 207 | Person | Sign in through the provider after a restore on the same box | Their group role was ended after the bundle was made | Allow without that role |
| 208 | Outside person | Act by a group role from a remote session | An open access window names them | Allow, up to the window's ceiling |
| 209 | Agent | Read a point | Its sponsor held Read there by a group role that was ended a second ago | Refuse: exceeds sponsor |
| 210 | Owner | End the access of an outside party who is the only other local Administrator | The site is owner-held; the owner administrators all sign in through the provider | Allow; the Security page says that no owner administrator can sign in with a password alone |
| 211 | The only unlinked owner administrator | Link their own account to the provider | The site is owner-held; an outside Administrator is unlinked | Refuse: `access_last_owner_administrator` |
| 212 | Administrator | Raise the provider sign-in limit from 30 to 60 days | Remote session, fresh second factor | Refuse: `setting_remote_cannot_widen` |
| 226 | Administrator, outside party | Disable the only owner administrator, end their grant, or publish an `access` draft without it | The site is owner-held; that owner administrator signs in only through the provider, so none has an unlinked password | Refuse each: `access_last_owner_administrator` |
| 227 | Outside person | Use a role from a group | The owner's side ended their group role on an owner-held site; an outside Administrator then made a role with the same rights and a row that maps their group to it | Refuse: right; only a row of an owner administrator's, or the role given back, counts for them |
| 228 | An owner administrator | Mark a contractor who signs in through the owner's provider as an outside party | Fresh sign-in; the contractor's role comes from a row with no end date | Allow; the mark stays at later sign-ins, and the row gives them nothing from the next request |

**Attached files** ([file-store.md](file-store.md)).

| # | Who | Asks | Situation | Expected |
| --- | --- | --- | --- | --- |
| 217 | Technician | Add a photo to a checkout run, then a nameplate photo to its unit | Any | Allow both |
| 218 | Technician | Add a manual to the unit | Any | Refuse: no Equipment documents right |
| 219 | Technician, outside party | Remove their own photo, with a reason | No sign-off covers the run | Allow; the row and the digest stay |
| 220 | Engineer | Remove somebody else's photo | No sign-off covers it; the sign-in is not fresh | Refuse until they sign in again |
| 221 | Administrator, outside party | Remove a photo they added | A sign-off covers it; fresh sign-in, reason given | Refuse: `access_needs_owner_administrator` |
| 222 | An owner administrator who is vouched for | The same request | Fresh sign-in, reason given | Allow; the page says who removed it and why |
| 223 | Agent, or an application with a token of either kind | Read a photo's bytes; add, replace or remove a file | Its sponsor, or its own grants, hold every right | Refuse each: only a person in a session |
| 224 | Engineer | Download a controller backup | No Device restore right | Refuse; the answer does not say whether the file exists |
| 225 | Administrator marked as the site's own, whose account was made at first setup, or by an outside party before the site was owner-held | Remove a signed photo | Not confirmed; then confirmed by themself; fresh sign-in each time | Refuse both: `access_not_vouched_for` |
| 229 | Administrator marked as the site's own, whose account the one in case 225 made and confirmed | The same request | Fresh sign-in | Refuse: `access_not_vouched_for` |
| 230 | The administrator in case 225 | The same request | After they typed a code from `kelva-node recover` while signed in; fresh sign-in, reason given | Allow; the audit record names the act at the box |
| 231 | Engineer | Remove a controller backup | No Device restore right; fresh sign-in, reason given | Refuse |
| 232 | Administrator, outside party | Type a code from `kelva-node recover` to be vouched for | Signed in to their own account | Refuse: `access_needs_owner_administrator`; the code is not spent |

**Standing remote access for outside parties** ([remote-administration.md](remote-administration.md), owner question 2a). "Setting" below is that setting, and "flag" is the remote flag on an outside party's grant.

| # | Principal | Request | Context | Expected |
| --- | --- | --- | --- | --- |
| 112 | An owner administrator | Turn the setting on, then set the flag on an outside party's grant for 90 days | Local session, fresh sign-in, reason given | Allow both |
| 113 | Administrator, outside party | Turn the setting on; set the flag on their own or a colleague's grant; move a flag's end later | Local session, fresh sign-in, reason given | Refuse each: `access_needs_owner_administrator` |
| 114 | Administrator, outside party | Renew a colleague's flagged grant, or raise it from Technician to Administrator | Local session, fresh sign-in | Refuse: `access_needs_owner_administrator`; the same edit is allowed once the flag is off, unless the owner's side ended that access |
| 115 | Administrator, outside party | Reset the second factor of a flagged colleague, or of an owner administrator | The site is owner-held; local session, fresh sign-in | Refuse: `access_needs_owner_administrator` |
| 116 | An owner administrator | Turn the setting on, set the flag, or renew a flagged grant | Remote session, fresh second factor | Refuse each: `setting_remote_cannot_widen` |
| 233 | An owner administrator | Accept an update whose preflight names a flagged grant that could do more | Remote session, fresh second factor; then local, fresh sign-in | Refuse: `setting_remote_cannot_widen`; then allow |
| 234 | Administrator, outside party | Accept the same update | Local session, fresh sign-in; their own grant is the one named | Refuse: `access_needs_owner_administrator`; the accept is allowed once the flag is off and the preflight has run again |
| 235 | Person, outside party | Sign in from afar | A rollback; since the update an owner administrator had disabled them and ended their window | Refuse; an outside Administrator who turns them on again is refused too: `access_needs_owner_administrator` |
| 236 | Engineer, outside party | Read a point | Remote; an update returned by itself; setting on and flag live in both stores, the flag's end earlier in the failed one | Allow until the earlier end; refuse if either store has the setting off or no live flag |
| 237 | Operator of the owner's staff | Any remote request | An update returned; they were disabled in the window and the failed store cannot be read; then somebody opened the switch at the console | Refuse: no grant has the remote flag any more; they are on the list that an Administrator goes through |
| 238 | Engineer, outside party | Any remote request | A restore; their window was open in the bundle and had been ended since | Refuse: the window is ended |
| 239 | Engineer, outside party | Any request | A rollback; since the update the end of their grant was brought forward to tomorrow | Allow on site until tomorrow, then refuse |
| 240 | Security administrator | Disable a person whose grant has the flag | The health window of an update | Allow; the revision is published, and a return keeps the person disabled |
| 241 | The last owner administrator | Sign in | A rollback; their account was disabled since the update by somebody who had made another one, and the older store has no other | Refuse; the rollback screen said that nobody would be left, and a High alarm names `kelva-node recover` |
| 242 | Any | Any remote request | The power went after the swap of a return and before the ends were carried over | Refuse: the carry-over file is there, so the switch counts as closed; the node serves the site and the console |
| 243 | Engineer | Sign in on site | A rollback; since the update they had been disabled, and enabled again the day after | Allow: the end no longer holds in the newer store |
| 244 | Engineer, outside party | Read a point on site | A rollback; since the update a publish of the `access` section had taken their only grant out | Refuse: the grant is ended |
| 245 | Person whom an Administrator disabled in the window | Any request on site, after they signed in and changed their password | An update returned and the ends were carried over minutes after the start | Refuse from the moment the ends are in: their own act gives nothing back |
| 117 | Agent | Turn the setting on, or set the flag | Sponsor is an owner administrator | Refuse: agent |
| 118 | An owner administrator | Set the flag for a year | Longest flag length is 90 days | Refuse: `setting_out_of_bounds` |
| 119 | Engineer, outside party | Read a point | Remote, no window, setting on, flag not ended | Allow, inside the remote ceiling; the audit record names the standing flag |
| 120 | Engineer, outside party | The same request | The flag ended yesterday; the grant has a year left | Refuse: no window and no live flag |
| 121 | Engineer, outside party | The next request of an open remote session | The setting was turned off a second ago | Refuse, and the session ends |
| 122 | An owner administrator | Publish a draft or a site directory import that sets the flag | The setting is off | Refuse at publish: `access_standing_remote_off` |
| 123 | Engineer whose grant carries the flag | Any remote request | Marked as an outside party a second ago | Refuse: the change of mark took the flag off |
| 124 | Administrator, outside party | Apply an update, or change the release channel to candidate | Remote, setting on, live flag, no window | Refuse: `setting_remote_update_not_allowed` |
| 125 | Agent sponsored by an outside party | Read a point | Remote; its own flag is live, its sponsor's flag was taken off | Refuse: exceeds sponsor |
| 126 | Any | Any remote request by an outside party with no open window | After a restore of a bundle in which the setting was on | Refuse: a restore leaves the setting off and outside grants unflagged |

**Occupant requests, comfort calls and the space read** ([occupant-services.md](occupant-services.md)).

| # | Principal | Request | Context | Expected |
| --- | --- | --- | --- | --- |
| 213 | Viewer | End an occupant request, or resolve a comfort call | Sees both lists | Refuse: right |
| 214 | Agent | Log or resolve a comfort call | Its grant names Comfort calls | Refuse: agent |
| 215 | Application, a tenant app | Read the summary of a space outside its grant | A space that exists | The entry of an id that does not exist |
| 216 | Application, a tenant app | Read another app's request | The same space, both hold Invoke there | The answer of an id that does not exist |

**Commissioning findings, unit values and roll outs** ([engineering-workflows.md](engineering-workflows.md)).

| # | Principal | Request | Context | Expected |
| --- | --- | --- | --- | --- |
| 246 | Technician | Record the inspection of a finding on a point of the allow list | Another person claimed the fix | Refuse: a checkout exists for it |
| 247 | Technician | Record the inspection of a finding on equipment with no test named | They claimed the fix; then another person did | Refuse; then allow |
| 248 | Technician | Take “stops sign-off” from a finding, or accept it as it is | Any | Refuse: right |
| 249 | Agent | Open a finding; then claim its fix | Commissioning findings under a grant | Allow, stopping no sign-off; refuse: agent |
| 250 | Agent | Publish its own draft that changes a unit value | Level 4, holds Publish | Refuse: read behaviour |
| 251 | Person with Publish and no Promote on the unit | Publish an assumed value | An active deployment reads it; then none does | Refuse: right; then allow |
| 252 | Engineer | Confirm a roll out over ten units | Their Promote covers nine | Refuse, naming the tenth |
| 253 | Engineer, outside party | Resume their roll out, on site | Confirmed from afar; their access window ended an hour ago | Allow, as a new confirmation; the roll out had stopped when the window ended |
| 254 | Operator | Stop a roll out; then resume it | Holds Trip Stop automation, not Promote | Allow; refuse: right |
| 255 | Engineer | Resume a roll out | Stop automation is tripped | Refuse until it is reset |
| 256 | Agent | Start, resume or stop a roll out | Sponsor holds Promote | Refuse: agent |
| 257 | Technician | Name a test for a finding on equipment | They claimed its fix; then another person did | Refuse; then allow |
| 258 | Engineer | Put the earlier revision back on the units of a roll out | Stop automation is tripped; a person holds one of the units | Allow, writing nothing; the held unit is left alone and named |

**Remote address ranges and the confirm window** ([remote-administration.md](remote-administration.md), [configuration-identity.md](configuration-identity.md)).

| # | Principal | Request | Context | Expected |
| --- | --- | --- | --- | --- |
| 259 | Administrator | Add a remote address range that holds the address of their own session | Site network, fresh sign-in | Refuse: `remote_range_own_address` |
| 260 | Administrator | Add the same range | Signed in at the console | Allow, at once; the plan names each open session that becomes remote |
| 261 | Administrator | Change the remote address ranges | Site network, through a named proxy | Refuse: `remote_range_by_proxy` |
| 262 | Administrator, outside party | Remove the remote address range of the site's VPN | In the building; the site is owner-held | Refuse: `access_needs_owner_administrator` |
| 263 | Agent | Confirm or undo a reachability change | Sponsor is an Administrator | Refuse: agent |
| 264 | Administrator, outside party | Confirm or undo a change of the settings of the provider marked as the site's own | The site is owner-held; fresh sign-in through the changed path | Refuse: `access_needs_owner_administrator` |

**Rules over several settings** (“Scopes, and which value wins”).

| # | Principal | Request | Context | Expected |
| --- | --- | --- | --- | --- |
| 265 | Administrator | Raise a service's restart limit to 20 in 10 min | Fresh sign-in, reason given; stall limit and back-off at their defaults | Refuse: `setting_rule_broken`, with the values |

**Site ranges and locks.**

| # | Principal | Request | Context | Expected |
| --- | --- | --- | --- | --- |
| 266 | Engineer | Lock the shelve length at the site's value | Holds the right of the Alarm operations group; fresh sign-in, reason given | Refuse: `setting_loosen_needs_admin` |
| 267 | Administrator | Lock the shelve length at the site's value | Fresh sign-in, reason given; one building has a shorter one of its own | Allow; the answer names the building's value, which no longer counts |

## Agents

Agents read and explain every setting, and may fill a draft of settings changes that a person publishes (owner question 5). For an operated setting, which has no draft, an agent raises a proposal (AIO-158) that a person with the right approves. An agent changes no setting itself, whatever its grants, and its label publishing never carries a settings row. A standalone agent follows the same rule.

## Audit, history and profiles

- **One record per change,** in the same transaction: key, scope, old value, new value, direction, principal, origin and road, and the reason. A change that needs Administer access requires a reason.
- **Changed from default.** One view lists every setting whose effective value differs from the shipped default, by group and scope, with who changed it and when. It is the first page a handover or an audit reads.
- **Value history.** Each setting keeps its history like any operated field.
- **Posture.** The posture view gains one row per group that holds a looser-than-default safety setting.
- **Settings profiles** (`v0.17`, owner question 8). An integrator's standards (poll classes, alarm philosophy, notification routes, commissioning values) can be exported as a named profile: a partial site directory holding only `settings/`. `kelva site plan` and `apply` bring it into another site as a draft through the normal publish path, so every looser value, and every range or lock, still needs that site's Administrator. Profiles carry no secrets and no box settings.

## Tunables compiled in today

Read on `development` at 9e12b39. These move to the register; the issue for each crate names its list.

| Where | Value | Becomes |
| --- | --- | --- |
| `kelva-drivers` `bacnet/settings.rs`, `Limits::default` | Poll interval 5 s; 3 misses before offline; timeout 3 s; longest call 15 s; 10 requests a second; probe wait 60 s; inventory 4,096 objects or 10 min; scan wait 3 s; 10,000 exchanges kept | Collection settings per network and device. The thin slice's file cannot set any of them today |
| `kelva-drivers` `bacnet/connection.rs`, `listening.rs` | 32 properties a request; 4 one by one; 256 queued frames | Device profile settings under ceilings |
| `kelva-runtime` `instance.rs`, `continuity.rs` | Warming limit 5 min; continuity tolerance a quarter period | `runtime.warming_limit`, 1 to 60 min, lower is safer, per deployment. The tolerance stays a constant |
| `kelva-node` `node/specs.rs`, `node/start.rs` | Stop limit of each part, core and service; longest start step 20 s | They stay constants until AIO-553: a core part that is cut off early leaves claims on equipment, a recorder loses fault events, and the time of the whole stop is their sum. AIO-553 says whether one of them may be longer |
| `kelva-base` `store.rs` | Store lock guard of a service 2 s | A constant until AIO-553, together with the stop limits, because the stop limits of the recorder and the state writer are worked out from it |
| `kelva-node`, the daily store check (AIO-448, AIO-1269), from v0.3.1 | 5 minutes for a run, at 03:30 | Constants until AIO-553, then box settings |
| `kelva-points` `command/path.rs` | Retry 1 s doubling to 60 s; 5 min while a device is lost; claim abandoned after 24 h | Command settings with floors |
| `kelva-api` `limits.rs` | Page 100, at most 500; commands per minute 30 | Settings under ceilings |

These stay constants, listed as fixed floors: the continuity tolerance of a quarter period, which the engine’s owner decided; the stall limit of the core parts, the stop limits of all parts and the longest step of a start; the clock’s 2 minute wait after a boot, until a later issue makes it the site setting that the owner decided, 5 minutes at most; command authority’s own limit of 10 minutes on that wait ([command-authority.md](command-authority.md), “Leases across a restart”); the ledger's pauses and queue sizes, the API's request head limits (64 KB, 256 fields), protocol ranges (instance and property numbers), the 16,384 bytes of a journal entry’s body and its 1,024 side subjects ([data-and-service-patterns.md](data-and-service-patterns.md)), the bounds on an ID token and its group claims ([configuration-identity.md](configuration-identity.md), “Roles from a provider group”), the folding times and the name count of a security notice and the 24 hours for which the notice of a mail change may still use the old relay ([notifications-escalation.md](notifications-escalation.md)), and the identifier layout; the 500 pairs, 48 KiB, batches of 25 and 2 hours of a set started in trial; the findings report’s 200 cases, 1 MiB, one-hour preview, 20 seconds, preview counts, 128 MB in all, text lengths, 48 KiB of words and logo size ([fault-detection.md](fault-detection.md)); the bounds of a file pack’s rule choices ([engineering-commissioning.md](engineering-commissioning.md)); and the subscription, snapshot and layout bounds of [graph-views.md](graph-views.md), “Limits”.

## Owner decisions

| # | Question | Answer |
| --- | --- | --- |
| 1 | Do settings come from one register declared in code? | Decided 2026-12-20: yes, as recommended |
| 2 | Where do per-box settings live? | Decided 2026-12-20: in the store, changed live under Administer node; the file keeps only what is needed before the store opens, as recommended |
| 3 | Who may make a setting less safe? | Decided 2026-12-20: Administrator with a fresh sign-in and a reason; safer or neutral changes need the group's right, as recommended. Amended 2026-12-20 (build lead review): every change in a safety group is an authority change, whatever its direction, as `command-authority.md` already requires for limits and the level table. The same holds for every change of a site range or a lock (design lead, 2026-12-27) |
| 4 | Which roles change which groups? | Decided 2026-12-20: Engineer tunes most groups, Administrator the rest, as recommended |
| 5 | May agents change settings? | Decided 2026-12-20: no; they read, explain and draft, as recommended |
| 6 | May a site tighten the shipped bounds? | Decided 2026-12-20: yes, site ranges and locks, as recommended |
| 7 | Do site-defined roles move into the first release? | Decided 2026-12-20: yes, as recommended; at `v0.11.2` since 2026-12-22 |
| 8 | Can settings move between sites as a profile? | Decided 2026-12-20: yes, as recommended; at `v0.17` since 2026-12-22 |
| 9 | Does a role exist that can cut off access and never grant it? | Decided 2026-12-21: yes, the End access right and a Security administrator role, as recommended |
| 10 | Does the first release ship a ready-made Owner role? | Decided 2026-12-21: yes, as recommended |
| 11 | Do providers and energy managers get a role with no equipment writes? | Decided 2026-12-21: yes, one shared Analyst role, as recommended. Until a site splits it with site-defined roles (`v0.11.2`), an outside fault firm that holds it can also change energy records |

## Follow-up work

| Work | Milestone |
| --- | --- |
| Settings register in `kelva-base`: the declarations, their checks, the gate check and the guide's reference (AIO-549) | `v0.2` |
| The BACnet driver limits, per network and device (AIO-550) | `v0.3` |
| Which value holds, the rules over several settings and the direction of a change (AIO-1272) | `v0.4` |
| Rights register and the Cedar schema generated from it, with the permission check (AIO-113); this change moves it from `v0.2` in the API note's amendment 8 | `v0.4` |
| Settings operations (list, explain, change) with direction, bounds and the cases of the settings present at v0.4; later cases (to 232) land with their features | `v0.4` |
| The `kelva` tool's sign-in, over a loopback address or by a typed code, and `kelva settings list`, `explain` and `change` over those three operations: the way a person reads and changes settings until the workspace pages arrive (AIO-814) | `v0.4` |
| Box settings in the store, Administer node, the drop-in written by the node updater | With the supervision work |
| Remaining compiled-in tunables moved to the register, one issue per crate owner | `v0.4` to `v0.6` |
| Site ranges and locks, changed from default, posture rows | `v0.8.1` |
| Workspace settings pages and personal preferences, generated from the register | `v0.8.1` |
| Settings profiles | `v0.17` |
| Security administrator, Owner and Analyst with the other built-in roles; a right takes effect when its feature lands (Fault work and Case triage at `v0.5.1`, Comfort calls at `v0.5.2`, Accept handover and Energy work with theirs) | `v0.4` |
| Site-defined roles | `v0.11.2` |
| The provider sign-in limit (AIO-269), linking (AIO-469), and roles from a provider group with the list of rights a group never gives, its forbid rule and its proof (AIO-953); cases 173 to 212 and 226 to 228 | `v0.17` |

The settings pages stay at `v0.8.1` (design lead, 2026-12-21, AIO-557). Collection (`v0.3`), alarm (`v0.5`) and command (`v0.6`) settings arrive earlier, but the only real site before `v0.12` is an install of `v0.5.2`, which reads and commands nothing, so until `v0.8.1` they are read and changed with `kelva settings`, and on that install until it moves to `v0.12`. The commands follow the tool's rules: JSON on stdout, the node's reason code on a refusal, and a change that needs Administer access asks for its reason and needs a sign-in fresh enough for the operation; the tool never checks bounds or direction itself.

The supervision, node updater, remote administration and certificates notes take their settings groups from this note.

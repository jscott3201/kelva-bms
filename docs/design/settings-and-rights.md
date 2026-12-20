# Kelva settings and rights design note (AIO-548)

Status: accepted by the owner on 2026-12-20, with all eight owner questions answered as recommended (see Owner decisions). Design only: nothing here is built. Tracked on AIO-548. It extends the configuration and identity note (AIO-17) and changes one of its decisions: site-defined roles move into the first release.

## Summary

Every tunable value in the node comes from **one settings register**, declared once in code, with a shipped default, bounds, the direction that is safer, the scopes where it may be set and the settings group it belongs to. Every right comes from **one rights register** beside it. Cedar's schema, the roles, the workspace settings pages, the API's settings operations and the guide's settings reference are generated from the two registers.

The owner's stance (2026-12-20): tighter controls are fine, but most parts of the system need rich settings with sensible defaults, so integrators and administrators can do non-default work. The design keeps both:

1. **One settings register.** Each setting is declared once. The gate refuses a tunable written as a literal outside it.
2. **Scopes, most specific wins.** Shipped default, site, building or class or equipment (or network and device, or deployment), role, then person for personal preferences. Explain shows where a value comes from.
3. **Three homes.** The node settings file keeps only what the node needs before its store opens. Box settings and site settings live in the store, change while the node runs, and are journaled.
4. **Tighter controls are settings too.** An Administrator may narrow a setting's range for the site and lock it.
5. **Safer is easy, looser is authority.** A change toward the safer side needs the group's right. A looser change needs Administrator, a fresh sign-in and a written reason.
6. **Fixed floors are not settings.** A bound that keeps a fault from reaching equipment, or keeps "local" meaning local, is a constant the register shows and no one changes.

## Decisions this note respects

| Decision | What it means here |
| --- | --- |
| Four kinds of data; the store is the authority; configured and operated fields ([configuration-identity.md](configuration-identity.md)) | Settings are site configuration or box state in the store, each field configured or operated |
| Changes to grants, limits and the level table need Administer access and a fresh sign-in; narrowing authority applies first ([command-authority.md](command-authority.md)) | The safer-direction rule below is the same asymmetry, applied to every setting |
| Cedar is the permission engine; shipped refusals are forbid policies with reason codes; grants become permits built from typed fields (AIO-59, AIO-113) | Settings add resources, actions and shipped rules in the same form |
| Agents publish only label and additive changes (AIO-17 question 3) | Settings are neither, so agents only draft them |
| Node settings, interface roles, recover and decommission stay console only (owner, 2026-12-20, AIO-177) | The node settings file keeps that rule; box settings in the store are a separate home |
| Remote administration: changes that widen remote reach are never made from a remote session (remote administration design pass, 2026-12-20) | A shipped rule below |
| Formats stay at revision 1 until 1.0 | The register and the `settings/` files of the site directory change in place |

## What a setting declares

A setting is a typed value with a key, a default and rules, declared in a register in `kelva-base`. Each crate declares its own settings there, as it declares its id prefixes in the one prefix register.

| Field | Meaning | Example: shelve length |
| --- | --- | --- |
| Key | Stable dotted name, never reused | `alarms.shelve.length` |
| Type and unit | Duration, count, rate, ratio, choice, flag, list or range, with units as the units note defines | Duration |
| Default | The shipped value | 8 h |
| Bounds | The range a site may choose from. A value outside is refused with the reason, never clamped | 5 min to 7 d |
| Safer direction | Lower, higher, on, off, or none | Lower |
| Fixed floor | A limit no setting can pass, where one exists | None |
| Scopes | Where it may be set | Site, class, role |
| Personal | Whether a person may set it for themselves | No |
| Group | Its settings group, which names its Cedar action | Alarm operations |
| Configured or operated | Configured changes through a published revision; operated changes at once with an audit record | Operated |
| Takes effect | At once, next cycle, next start of a part, or node restart | At once, for new shelves |
| Owning note | The design note that explains it | Alarm handling |

From the register the build generates the JSON Schema of the `settings/` part of the site directory, the workspace settings pages, the API's settings operations, the guide's settings reference and the Cedar schema attributes. A gate check refuses a setting with no bounds, no owning note or no guide row.

**Constants in code.** A duration, rate, count or size that a site might tune is read from the register. A constant may stay in code only if it is a protocol limit or a bound against hostile input, and it is then listed in the register as a fixed floor so the guide shows it.

## Scopes, and which value wins

A setting may be set at the scopes it declares. The most specific value wins:

1. Shipped default.
2. Site.
3. Building or space, then equipment class, then one piece of equipment. Collection settings use network, then device; runtime settings use the deployment.
4. Role, for settings that differ by role, such as override ceilings and second factor.
5. Person or workstation, only for personal preferences: units, locale, clock format, subscriptions, the audible cue.

**Explain** answers "why is this the value here": the effective value, the scope it came from, the default, any site range or lock, and the journal record of the last change. People and agents use the same read operation.

## Three homes

| Home | Holds | Changes | In export and bundle |
| --- | --- | --- | --- |
| Node settings file (`/etc/kelva/node.toml`) | What is needed before the store opens: data directory, listeners and ports, interface roles, certificate paths, trusted proxies | On the box, through `kelva-node --check`, at restart; console only | Bundle only, as a reference copy |
| Box settings, in the store | Per-node tuning: supervision figures, runtime sizes, the API overload limit, parser child limits, scan threads | Live, through the API, with the Administer node right; journaled | Bundle; the site directory tags them with the node id |
| Site settings, in the store | Every other setting, at site and narrower scopes, and personal preferences | Configured ones through a published revision; operated ones at once | Both, as `settings/` in the site directory |

A systemd figure the unit itself reads (`WatchdogSec`, the restart delay, `MemoryHigh`, `MemoryMax`) is a box setting whose wanted value the node records; the node runs sandboxed and cannot write its own unit, so the node updater writes the drop-in, checking the bounds again, before the next restart. It takes effect at that restart, and the settings page says so. The hardware watchdog is an install-time setting the node only shows (supervision-recovery.md, Settings). A restore onto other hardware lists the box settings for a person to keep or reset instead of applying them, because runtime sizes and memory limits belong to the box.

## Site ranges and locks

An Administrator may tighten the rules for a site without code (owner question 6):

- **Site range.** Narrow a setting's bounds for the site, such as shelve length at most 24 hours. Narrower scopes then choose inside it.
- **Lock.** Fix the site value so no narrower scope, role or person overrides it, such as units of display for a site that reports in SI only.

Adding a range or a lock is a safer change. Removing one, or widening a site range, is a looser change.

## Safer and looser changes

The node works out the direction of every change from the register, never from the caller (owner question 3).

| Change | Class (configuration note) | Who |
| --- | --- | --- |
| A personal preference | Operated, own row | The person |
| A setting with no safer direction (units, locale, poll class, report targets) | Label for display settings; read behaviour for collection settings | The group's right |
| Toward the safer side, adding a range or a lock | Applied first and at once, like any narrowing of authority | The group's right |
| Away from the safer side, removing a lock, widening a site range | Authority: Administer access, a fresh sign-in and a written reason | Administrator |
| How people reach the node (listeners, identity providers, remote ranges) | Reachability, with the confirm window | Administrator, local where the remote rules say so |

## Settings groups and who changes them

Each group has one Cedar action and one Change settings right. Owner question 4 set who holds each:

| Group | Holds settings such as | Change settings right held by |
| --- | --- | --- |
| Display and locale | Units of display, locale, clock, first day of week, time zone, energy totals unit, fiscal year | Administrator for the site; each person for their own |
| Collection | Poll classes, request budgets and rates, timeouts, misses before offline, inventory limits, subscription sizes, lost time limit, event information poll | Engineer |
| Runtime and sequences | Warming limit, continuation limit, frame continuity tolerance, settling time, input gate reactions, schedule hold limit, the closed-loop bench waiver | Engineer, per deployment through its revision |
| Alarm philosophy | Priority bands, classes and acknowledgement rules, chatter, metric targets, which fault severities post alarms, who notifies for mirrored alarms | Engineer |
| Alarm operations | Shelve, maintenance, out of use and commissioning lengths and ceilings | Engineer |
| Notifications | Routes and steps, repeats, rate limits, detail form per channel, quiet hours, role default subscriptions | Engineer |
| Faults | Trial length, severity overrides, which cases post alarms | Engineer |
| History and energy | Recording policy, retention rules, interval tolerance, degree-day bases, month close, blended rates, emissions basis | Engineer |
| Commissioning | Test values, strokes at once, feedback judgement | Engineer |
| Diagnostics | Capture bounds, counters promoted to health points | Engineer |
| Command and safety | Override defaults and ceilings, review dates, agent refusal threshold, behaviour on loss, safe values, node-held ranges, Emergency priority, commands per minute | Administrator |
| Device actions | Each device action enabled per network or device | Administrator |
| Access and sessions | Session limits, fresh sign-in window, lockout, second factor per role, outside-party grant end, second person to publish, agent publishing, audit retention | Administrator |
| Remote access | The remote administration settings | Administrator |
| Supervision and resources | The supervision note's settings | Administrator, through Administer node |
| Platform | Update check and window, host firewall profile, chain head sent off the box, backup schedule | Administrator |
| AI and agents | AI on or off per site, role and capability | Administrator |
| Integration | Allowed browser origins, the read-only Haystack and Brick view, demand response programs and reports, the Load Control object | Administrator |

A looser change in any group still needs Administrator under the rule above, so an Engineer tunes collection, alarms, faults, history and commissioning daily without holding Administrator, and the owner's Administrator keeps everything that loosens safety, access or the node.

## The rights register

Every right the notes name is declared once, with the roles that hold it and whether it is for people only or granted by name only. Cedar's action groups, the six roles, site-defined roles and the authorization matrix (AIO-410) are generated from it.

| Right | Allows | Held by role |
| --- | --- | --- |
| Read | Read points, model, alarms, history | Viewer and up |
| Write, with a level ceiling | Claim a point | Operator and up, ceiling per role |
| Invoke | Operator actions | Operator and up |
| Operate alarms | Acknowledge, shelve, maintenance, out of use, within the site's bounds | Operator and up |
| Shelve Critical | Shelve or end an active Critical alarm | By name only |
| Diagnose | Passive toolbox tools, traces, probes | Technician and up |
| Capture | Start a frame capture | Technician and up |
| Test write and commissioning | Test writes, stroke runs, checkout | Technician and up |
| Each device action | Time sync, reinitialize, communication control, acknowledge on controller, field schedule write | None by default; one right each |
| Edit drafts, Publish | Draft and publish configuration | Engineer and up |
| Accept, Promote | Accept a class; promote a deployment | Engineer and up; people only |
| Engineer alarms | Alarm rules, classes, routes, testing a rule | Engineer and up |
| Change settings, one per group | That group's settings, toward the safer side or where no direction exists | As the groups table says |
| Administer node | Box settings; parts operations | Administrator |
| Administer access | People, agents, roles, grants, limits, the allow list, the level table; reset a stop switch; any looser setting change; site ranges and locks | Administrator |
| Back up; Restore and update; Manage secrets; Read audit | As the configuration note defines | Administrator; Read audit also Auditor |
| Emergency level; Until released | As the command authority note defines | By name only, to a person |

## Site-defined roles

The six fixed roles still ship. From the first release (`v0.10`), a site may also define roles (owner question 7, changing the timing of AIO-17 question 9):

- A site-defined role is a named set of rights from the register, built as a Cedar action group.
- It never holds a by-name right (Emergency level, until released, Shelve Critical) and never a people-only right for an agent.
- It is never wider than Administrator, and nobody can create a role wider than their own rights.
- A role is part of the `access` section: an authority change, published by a person with Administer access and a fresh sign-in.

## How settings meet Cedar

Settings use Cedar the way grants do: typed rows become entities and policies built from their fields, never policy text.

- **Schema.** A resource type `Setting` whose parent is a `SettingGroup`, under the site tree, so a grant can scope to a group and to a building or class. A personal preference is a resource owned by the person.
- **Actions.** One action per group (`settings.change.collection` and so on) inside an action group "Change settings". `settings.read` and `settings.explain` sit in Read. Box settings and parts operations sit in "Administer node".
- **Context the node computes.** Before the engine is asked, Rust reads the register and works out the change's direction (safer, looser, neutral), whether it adds or removes a lock or widens a site range, and whether it widens remote reach. That joins the context beside origin, freshness and second factor.
- **Bounds first, in Rust.** A value outside the register's bounds, a site range or a lock is refused before Cedar with `setting.out_of_bounds`, `setting.outside_site_range` or `setting.locked`. A fixed floor is not a setting, so no policy reaches it.
- **Shipped forbid rules.** A looser change needs Administer access and a fresh sign-in (`setting.loosen_needs_admin`). A change that widens remote reach is refused from a remote session (`setting.remote_cannot_widen`). An agent may not change a setting (`setting.agent`, owner question 5). A person changes their own preferences and nobody else's (`setting.not_yours`).
- **Settings the shipped rules read.** Which origins count as local, second factor per role, agent publishing, second person per section: attributes of the site and role entities, rebuilt at each publish. A setting that must bite on the next request, such as agent publishing switched off, is given with each request like the stop switches.
- **Proofs.** The solver proofs extend to two more safety rules: no grant set lets a looser change pass without Administer access and freshness, and no grant set lets an agent change a setting.

### Acceptance cases

These extend the forty cases of the configuration note and belong to the acceptance set of the permission check (AIO-113).

| # | Principal | Request | Context | Expected |
| --- | --- | --- | --- | --- |
| 41 | Engineer | Shorten a network's poll interval | Inside the register's bounds | Allow |
| 42 | Engineer | Raise the network request rate above the default | Looser | Refuse: needs Administrator |
| 43 | Administrator | Raise the request rate | Fresh sign-in, reason given | Allow |
| 44 | Engineer | Set shelve length to 3 days | Site range is at most 24 h | Refuse: outside site range |
| 45 | Operator | Set their own units to US customary | Personal preference | Allow |
| 46 | Operator | Change the site units of display | No Display right | Refuse: right |
| 47 | Person | Set their own clock format | Locked by the site | Refuse: locked |
| 48 | Administrator | Declare a new remote address range | Remote session | Refuse: remote cannot widen |
| 49 | Agent | Change any setting | Holds every grant its sponsor holds | Refuse: agent |
| 50 | Administrator | Raise a service's restart limit to 20 in 10 min | Fresh sign-in, reason given | Allow, journaled with old and new value |
| 51 | Administrator | Turn off restricted start | Fresh sign-in | Refuse: fixed floor |
| 52 | Engineer | Add a history delete rule | Looser | Refuse: needs Administrator |

## Agents

Agents read and explain every setting, and may fill a draft of settings changes that a person publishes (owner question 5). An agent changes no setting itself, whatever its grants. A standalone agent follows the same rule.

## Audit, history and profiles

- **One record per change,** in the same transaction: key, scope, old value, new value, direction, principal, origin and road, and the reason. A looser change requires a reason.
- **Changed from default.** One view lists every setting whose effective value differs from the shipped default, by group and scope, with who changed it and when. It is the first page a handover or an audit reads.
- **Value history.** Each setting keeps its history like any operated field.
- **Posture.** The posture view gains one row per group that holds a looser-than-default safety setting.
- **Settings profiles** (`v0.6`, owner question 8). An integrator's standards (poll classes, alarm philosophy, notification routes, commissioning values) can be exported as a named profile: a partial site directory holding only `settings/`. `kelva site plan` and `apply` bring it into another site as a draft through the normal publish path, so every looser value still needs that site's Administrator. Profiles carry no secrets and no box settings.

## Tunables compiled in today

Read on `development` at 9e12b39. These move to the register; the issue for each crate names its list.

| Where | Value | Becomes |
| --- | --- | --- |
| `kelva-drivers` `bacnet/settings.rs`, `Limits::default` | Poll interval 5 s; 3 misses before offline; timeout 3 s; longest call 15 s; 10 requests a second; probe wait 60 s; inventory 4,096 objects or 10 min; scan wait 3 s; 10,000 exchanges kept | Collection settings per network and device. The thin slice's file cannot set any of them today |
| `kelva-drivers` `bacnet/connection.rs`, `listening.rs` | 32 properties a request; 4 one by one; 256 queued frames | Device profile settings under ceilings |
| `kelva-runtime` `instance.rs`, `continuity.rs` | Warming limit 5 min; continuity tolerance a quarter period | Runtime settings per deployment |
| `kelva-node` `node/parts.rs`, `node/start.rs` | Stop budgets per part; longest start step 20 s | Supervision box settings, with floors |
| `kelva-points` `command/path.rs` | Retry 1 s doubling to 60 s; 5 min while a device is lost; claim abandoned after 24 h | Command settings with floors |
| `kelva-api` `limits.rs` | Page 100, at most 500; commands per minute 30 | Settings under ceilings |

These stay constants, listed as fixed floors: the ledger's pauses and queue sizes, the API's request head limits (64 KB, 256 fields), protocol ranges (instance and property numbers), and the identifier layout.

## Owner decisions

| # | Question | Answer |
| --- | --- | --- |
| 1 | Do settings come from one register declared in code? | Decided 2026-12-20: yes, as recommended |
| 2 | Where do per-box settings live? | Decided 2026-12-20: in the store, changed live under Administer node; the file keeps only what is needed before the store opens, as recommended |
| 3 | Who may make a setting less safe? | Decided 2026-12-20: Administrator with a fresh sign-in and a reason; safer or neutral changes need the group's right, as recommended |
| 4 | Which roles change which groups? | Decided 2026-12-20: Engineer tunes most groups, Administrator the rest, as recommended |
| 5 | May agents change settings? | Decided 2026-12-20: no; they read, explain and draft, as recommended |
| 6 | May a site tighten the shipped bounds? | Decided 2026-12-20: yes, site ranges and locks, as recommended |
| 7 | Do site-defined roles move into the first release? | Decided 2026-12-20: yes, in `v0.10`, as recommended |
| 8 | Can settings move between sites as a profile? | Decided 2026-12-20: yes, in `v0.6`, as recommended |

## Follow-up work

| Work | Milestone |
| --- | --- |
| Settings register in `kelva-base`, its gate check, and the BACnet driver limits as its first settings per network and device | `v0.2` |
| Rights register and the Cedar schema generated from it; blocks AIO-113 | `v0.3` |
| Settings operations (list, explain, change) with direction, bounds and cases 41 to 52 | `v0.3` |
| Box settings in the store, Administer node, the drop-in written by the node updater | With the supervision work |
| Remaining compiled-in tunables moved to the register, one issue per crate owner | `v0.3` to `v0.4` |
| Site ranges and locks, changed from default, posture rows | `v0.6` |
| Workspace settings pages and personal preferences, generated from the register | `v0.6` |
| Settings profiles | `v0.6` |
| Site-defined roles | `v0.10` |

Notes on open landing branches (alarm handling, notifications, threat model, units and time, supervision, remote administration) take their settings groups from this note when they land.

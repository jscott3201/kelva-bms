# Kelva site model design note (AIO-9)

Exported on 2026-12-19 from the accepted note. This file is now the source: amend it by pull request. Diagrams were not exported; a line in italics marks where each one stands in the original.

Status: accepted by the owner on 2026-12-19 as the baseline, with all five owner decisions answered. Design only, nothing built or measured. Tracked on AIO-9; the binder request part answers AIO-61. Amended on 2026-12-19 with the corrections of the cross-feature reviews; the section “Amendments after the cross-feature reviews” lists each change and its source. Amended on 2026-12-20 with the graph store and SHACL validation decisions (see “Amendment: graph store and SHACL validation”). Amended on 2026-12-21 with tenant records (see “Tenants”; owner decisions of that day).

**Amended by [device-onboarding.md](device-onboarding.md) (AIO-871, owner, 2026-12-21).** The device profile and naming rule proposers, and review by equipment with accept and reject, arrive in v0.5.1 Faults, so a person can classify before templates and bulk acceptance arrive in v0.7.1. With AI on, an agent's main output is naming rules and profiles drafted from examples a person labels, checked by a rule trial and a proposal check against the pinned vocabulary pack before it writes them. The proposal check is a bounded dry run ("Amendment: graph store and SHACL validation"). A device's physical place is a model relation, `device_place` (device, space, mounted-in label), so a retired space fails the publish check like a retired population member.

**Amended on 2026-12-24 (owner, AIO-9).** Three answers, from a study of how people use and extend the vocabulary. A site may name its own equipment and point types, each under one released class (“Site types”); this replaces owner decision 4. A site tag is declared once before it is used (“Site tags”). A site can write its own equipment templates from v0.10.1 Engineer, before the file packs that carry them ([engineering-commissioning.md](engineering-commissioning.md), “Templates, naming rules and profiles”).

## Summary and recommendation

The site model is the node’s record of what the building is: its spaces, its equipment, its points, and how they relate. Drivers know where a value comes from. The site model knows what the value means. Fault rules, sequences, the workspace and agents all find their points through it.

The recommendation, in eight parts:

1. **Typed tables hold the model.** The crate `kelva-model` owns tables for site, building, space, equipment, group and the meaning of each point, in the node store, the one SQLite file the node’s crates share. The graph is generated from them and can be thrown away and rebuilt.
2. **Every fact is either proposed or accepted.** A class, an owner or a relation enters as a proposed fact with its source. Only an accepted fact is used for binding, for the graph and for automation.
3. **Rules, templates and imports propose. A person accepts.** Classification works with AI off through device profiles, naming rules, equipment templates and file import. With AI on, an agent adds proposed facts through the same door.
4. **Changes are drafted, then published** in the node’s one site revision stream (AIO-17), where the model is one section with its own digest. A revision never changes, and a record that relies on the model cites the site revision number and the model section’s digest. Running sequences and fault rules read published revisions only.
5. **A published change never moves a binding silently.** Each binding records the facts it relied on. A revision that changes one of them marks the binding for rebinding and lists it before the publish goes through.
6. **One pinned vocabulary pack.** Brick 1.5.0, the `oco:` extension at v0.1.0, QUDT 3.3.0 units and the binder’s equipment index ship inside the node, checked by digest. The engine pin fixes this set, so the node cannot move Brick on its own.
7. **Haystack tags are evidence coming in and a generated view going out.** The Brick class is the one stored meaning. Tags are derived from it.
8. **Two query paths.** The workspace and the hot paths read the typed tables. Oxigraph answers SPARQL over the published graph for data specialists, agents and export.

The owner decisions listed at the end were all answered as recommended, five on 2026-12-19 and three on 2026-12-24.

## Decisions already taken and scope

These are settled and this note builds on them.

| Decision | Where it came from |
| --- | --- |
| The working store is typed SQLite tables; a Brick graph is generated from them into Oxigraph for query and export | Owner, 2026-12-19, on AIO-9 |
| open-building-model stays a separate, paused repository; this note says what the node takes from it | Owner, 2026-12-18, on AIO-9 |
| A point has a stable id; its protocol address lives in per-protocol tables owned by the point layer | Driver binding note (AIO-8), accepted |
| The node collects only enabled points, not everything imported | Owner, 2026-12-19 |
| A person may bind an input by hand when the binder refuses; bulk binding is binder-only | Owner, 2026-12-19 |
| A sequence binding is an immutable revision per equipment; tuning makes a new revision | Sequence deployment note (AIO-31), accepted |
| Agents may propose deployments; only people promote them | Owner, 2026-12-19 |
| A replaced device suspends its bindings until a person confirms or the known device is back | Owner, 2026-12-19 and 2026-12-27 |
| Access control and fire systems are out of scope | Owner, 2026-12-18 |

In scope: the entities and relations, identity, how imported points get their meaning, Haystack tags, revisions and history, the generated graph, the vocabulary pin, how the binder request is built, and how people and agents query the model.

Out of scope: point addresses, polling and values (AIO-8); the write path (AIO-15); what a deployment is (AIO-31); the API’s shape and permissions (AIO-18, AIO-17); the fault service (AIO-16); portfolio models across sites, which belong to a reserved portfolio service.

## Entities and relations

The model has seven kinds of entity. Five are the usual ones. The sixth, the group, exists because loops and systems are not equipment and the binder asks about them by name. The seventh, the company, says who does work on the site and is not part of the building.

### Entities

| Table | One row per | Main columns | Class comes from |
| --- | --- | --- | --- |
| `site` | Site. One per node in the first release | id, location, climate data reference. The name and the time zone live only in the settings section of the configuration (AIO-17, AIO-548) | RealEstateCore `Site` |
| `building` | Building on the site | id, site, name, address, gross area | RealEstateCore `Building` |
| `space` | Level, room, zone or outdoor area | id, building, parent space, kind (level, room, HVAC zone, outdoor, other), name, area | RealEstateCore `Level`, `Room`, `Zone`, `HVACZone` |
| `equipment` | Unit or part of a unit: an air handler, its supply fan, a VAV box, a meter | id, class, parent equipment, space it sits in, template it came from, name, lifecycle state | Brick `Equipment` subclasses and the `oco:` ones |
| `equip_group` | Loop, system or named set: a chilled water loop, a hot water system, “north wing VAVs” | id, kind (loop, system, set), class, name | Brick `Loop` and `System` subclasses for loops and systems; none for a plain set |
| `point_meaning` | Meaning of one point | point id, class, owner (equipment, space, group or site), quantity, role note, lifecycle state | Brick `Point` subclasses and the `oco:` ones |
| `site_type` | The site’s own kind of equipment or point, from v0.7.1 (“Site types”) | id (`ty_`), kind, key, name, meaning, parent class, lifecycle state | Its parent, one released class |
| `company` | Company that does work on the site, from v0.9 Notify | id (`co_`), lifecycle state. The name is an operated record kept apart, so that it can be erased | None; not in the generated graph, the Haystack view or the Turtle export |

The company record, who may set a person’s company and how it differs from a tenant are in [alarm-handling.md](alarm-handling.md), “Companies” (AIO-984).

The `point` table itself belongs to the point layer (AIO-8): stable id, device, name, kind, unit, direction, poll class. The site model adds `point_meaning` beside it and never writes to `point`. A point with no `point_meaning` row is collected and trended but is invisible to binding.

Brick 1.5.0 as pinned carries RealEstateCore 4.0 inside it, so spaces use those classes with no second pin.

### Relations

A relation that has one target is a column. A relation that has many is a small link table. There is no generic triple table.

| Relation | Stored as | Brick term in the graph | Used for |
| --- | --- | --- | --- |
| Building is on a site; space is in a building or in a space | `building.site`, `space.building`, `space.parent` | RealEstateCore part and location terms | Navigation by location |
| Equipment is part of equipment | `equipment.parent` | `hasPart` / `isPartOf` | The fan of an air handler; binder `part` selector |
| Equipment sits in a space | `equipment.space` | `hasLocation` | Finding equipment on a floor plan or by room |
| Point belongs to an owner | `point_meaning.owner` | `hasPoint` / `isPointOf` | Every binder decision needs this edge |
| Equipment feeds equipment or a space | `feeds` (from, to, medium) | `feeds` | Air handler to VAV box to zone; binder `serving equipment` selector |
| Equipment or space is a member of a group | `group_member` (group, member) | `hasPart` on the loop or system | Loops and plant systems |
| Meter measures equipment, a space or a building | `meters` (meter, target) | `isMeteredBy` | Energy views, demand response baselines |
| A set of points belongs together | `pairing` (kind, ordered points, scope) | none; host fact | Binder `pair` and `role` constraints: the status and command of one actuator, two sensors on one loop |
| A complete set of members for an aggregate | `population` (scope, members, attested by, date) | none; host fact | “All zones this air handler serves”, needed for a maximum or an average |
| A device is mounted in a space | `device_place` (device, space, mounted-in label) | none; host fact | Finding a controller on site; the onboarding strip ([device-onboarding.md](device-onboarding.md)) |

Medium on `feeds` is a short closed list: air, chilled water, hot water, condenser water, steam, refrigerant, electricity, gas. It is as deep as the first release goes. Ducts, pipes and connection points are not modelled.

### Tenants

Added on 2026-12-21 (AIO-925). From v0.16 Tenants the model records which tenant held which spaces and meters, from when to when. Who held a suite on a given evening cannot be worked out later, so the node records it before anything reports on it. A site tag cannot do this: it has no dates.

The owner decided four things that day: tenants are kept with dates from v0.8 (moved to v0.16 on 2026-12-22); the statement per tenant comes after the first release; a tenant’s share of a shared meter is in the open node; rates, lease rules and charges are not. The rest of this section is the design lead’s, and the calls a site would notice are marked.

**Tenants are operated records, not part of a site revision** (design lead). They change with the people who rent, not with the building; nothing a program, a rule or a graph reads depends on them; and a revision is read, compared, exported and handed over by everyone who holds Read. So a change to a tenancy takes effect when it is saved, moves no site revision, and keeps every earlier version, like the other operated records ([data-and-service-patterns.md](data-and-service-patterns.md), “Record kinds”).

| Table | One row per | Main columns | Kind and key |
| --- | --- | --- | --- |
| `tenant` | Organisation that holds space in the building | id, name, external reference (what the site’s own accounting system calls it), lifecycle state | Operated record, `te_…` |
| `tenant_space` | Tenancy of one space | tenant or *vacant*, space, first day, last day or none | Operated record, keyed by space and ordinal, because a vacant row has no tenant |
| `tenant_meter` | A tenant’s use of one meter | tenant, meter, share, first day, last day or none | Operated record, keyed by tenant and ordinal |

All three are in the node store and belong to `kelva-model`. Each save has a number of its own, the *tenant change*, which the audit trail and the after-hours records cite.

- **Days are site days.** A tenancy runs from the start of its first day to the end of its last day in the site’s time zone, so the day clocks change has 23 or 25 hours. With no last day it is still running. A first day after the last day is refused.
- **One tenant per space at a time** (design lead). A save refuses two rows of one space that overlap, whether they name the same tenant, two tenants or *vacant*. A suite two tenants share is modelled as two spaces.
- **A space inherits.** A space with no row for a day takes the row of the nearest space above it that has one, so a tenant of a whole floor needs one row. A vacant suite on a leased floor therefore needs its own *vacant* row, which stops the inheritance. Ending a suite’s own tenancy hands it back to the floor’s tenant from the next day, and the preview says so and offers the *vacant* row.
- **Shares.** A share is a whole number of hundredths of a percent, from 1 to 10,000. The shares of one meter on one day add up to at most 100 % (design lead), and the rest is shown as unassigned; a save refuses more, and refuses two overlapping rows of one tenant on one meter. A tenant’s own meter is a share of 100 %. At first the node only stores the share. Splitting units by it comes with the statement per tenant, after the first release, and it splits units, never money.
- **No tenant is an answer.** A question about a day with no row returns “none recorded”, and a vacant day returns “vacant”; never the tenant before or after.
- **Leaving.** A tenant that leaves is retired, not deleted. Retiring a tenant, or publishing a revision that retires a space or a meter, is refused while a row on it is still open; the refusal names the space or meter, not the tenant, and says that a person with Tenant work ends the tenancy first. The preview of an ended tenancy also lists the grants whose scope covers its spaces, because a tenant app may still hold them, and the after-hours requests there that start later, for staff to keep or end. Ending a tenancy ends no request by itself.
- **Host facts.** Tenants are not in a site revision, the generated graph, the Haystack view or the Turtle export. The binder never reads them. A grant’s scope names spaces, not tenants (design lead).
- **Bounds, proposed.** 2,000 tenants, 20,000 rows of tenancies and shares together, and 20,000 rows in one import, checked before the file is parsed further. Name and reference are untrusted text, cleaned as `FieldText` and at most 256 and 64 bytes.

**Changes and corrections.** A person changes tenancies by hand or loads them from a file; one file is one save, taken whole or refused whole. A save is previewed first:

1. **Preview.** The node checks the rows and lists the after-hours records whose tenant the change would alter, with their number and hours per tenant ([schedules-calendars.md](schedules-calendars.md), “After-hours use records”). The model declares the question as an interface and `kelva-node` wires the schedule service to answer it, so `kelva-model` never depends on `kelva-schedules`. If the answer does not come, the save is refused and nothing changes. A change that would alter more than 5,000 records (proposed) is refused too, with the advice to split it by space or by dates.
2. **Save.** The save carries the preview’s token and a reason, and is refused if anything it listed has changed. The tenancy changes at once, and records opened from then on use it. A record already written keeps its tenant and is marked “correction waiting”, with the tenant the change gives. The schedule service writes the marks by following the numbered tenant changes with a cursor, so a crash after the save loses none; until its cursor reaches the newest change, every read of after-hours records says that corrections are still being worked out.
3. **Confirm.** A person accepts or declines each waiting correction (design lead), or all that one tenant change made in a single act, which shows the number and refuses if the list has changed since it was shown. Loading months of past tenancies uses the same act. Until then every read shows the earlier tenant and the mark.

A record whose tenant a person named or assigned is listed apart and is never part of the single act. A later change that touches the same record replaces the waiting correction. A correction may give a tenant that has since been retired, because that tenant did hold the space then.

**Personal data.** A tenant is an organisation, and the record has no contact and no lease text. But an organisation’s name can be a person’s name, and beside dated evening use it is then personal data, so name and reference are classed personal everywhere. To erase them, an administrator blanks both with every earlier version of them; the id, the dates and the hours stay. The audit record of an erasure or a rename says that the name changed, not what it was or became. Two limits, shown to the person who asks: a bundle or export made earlier still holds the name until it is deleted, and restoring such a bundle brings it back, so the erasure is done again after a restore.

**Rights.** Two rights cover all of this, and [settings-and-rights.md](settings-and-rights.md) says who holds them. *Read tenant records* reads names, tenancies, shares and after-hours records. *Tenant work* creates, names, renames and retires a tenant, saves and imports tenancies and shares, assigns a tenant to an after-hours record and confirms corrections. Read alone shows whether a space is let, not to whom. An export of the site directory holds the tenant files only for a person who also holds Read tenant records; for anyone else it leaves them out and its manifest says so. A backup bundle holds them, encrypted like the rest.

**Agents have no part in it.** An agent never holds either right, whatever its grant says. No agent tool returns a tenant’s name, a tenancy or an after-hours record, the model tools included, so none of it reaches a model provider through the node, and there is no proposal for a tenancy. A person can still have any assistant turn a list into an import file, and loads it themselves.

The reads and acts here are operations of the one API catalog like any other, marked not for agents.

**Tests the build owes.** A move on a clock change day; two rows that overlap by one day; a vacant suite on a leased floor; shares of 100.00 % and 100.01 %; a retired space with an open row; a correction to a past day before, during and after a restart; a revision, its difference and its export hold no tenant; an export with and without the right; an agent whose sponsor holds both rights is refused; a single act on a list that changed; a save while the schedule service is down, one over the record limit, and a crash between the save and its marks; an erased name after a restore; a name with control characters, and an import one row over the limit.

### Values for each unit

A number that a program needs and that differs from unit to unit, such as a box’s design airflow, is a row on the equipment: a name, a value with its unit and limits, a source, and proposed or accepted like every fact, an accepted one also confirmed or assumed. It changes through a draft and a publish, whose plan lists each running deployment that reads it with the old and new number. While a deployment in shadow or active reads a value, a publish that removes or renames it, changes its kind or unit, sets it back to proposed or moves its limits outside the input’s is refused. A change is of the class read behaviour, so an agent never publishes one, and an assumed number for an active deployment also needs Promote on the unit. At most 64 on one unit. The rules are in [engineering-workflows.md](engineering-workflows.md), “Values for each unit” (AIO-1069, v0.10; added 2026-12-22).

### Derived points

Some inputs are not a sensor. The library’s dictionaries hold 185 point rows, and 51 of them use an `oco:` class. Most of those are derived values such as `oco:Max_Zone_Damper_Position`: the highest damper position across every zone an air handler serves. The ontology describes the calculation. The host has to perform it.

The model stores a `derivation` for each one: the output point, the function, the population it runs over, the source point per member, and the fallback rule when feedback is missing. The output is a published point (AIO-194) with a stable id and no device. The point layer computes it when a source changes and at least every third of the age that it declares ([driver-binding.md](driver-binding.md), “Published points”), because a source that only grows stale is no change. It marks it bad when any member is missing or stale, because dropping a zone could hide the most open damper. The first release supports only the functions the ontology names. A person builds a derivation from a form, not from an expression language.

### Lifecycle of an entity

Buildings, spaces, equipment, groups and point meanings have the four states of a fact: proposed, accepted, rejected and retired (“What becomes of a fact”). Nothing is deleted. A retired row keeps its id and its history, and anything that referred to it is listed for review.

## Identity

Every entity gets an id once, when it is first accepted or first seen, and keeps it for life.

- **Form.** A type prefix and a ULID in lower-case base 32: `st_`, `bd_`, `sp_`, `eq_`, `gr_`, `pt_`. This is the form open-building-model’s evidence record already defines for points (`pt_` plus 26 characters), extended to the other entities.
- **Never derived.** An id comes from no name, address or path. Renaming an air handler, moving a point to another device or re-addressing a controller changes no id.
- **Never reused.** A retired entity’s id is never given to another thing. The same thing can come back under it, by a rollback, an apply or the node file, but for a grant and a group row, whose ids never come back ([configuration-identity.md](configuration-identity.md), “Acts that only take authority away”).
- **In the graph.** The IRI is `urn:kelva:` followed by the site id and the entity id. It is the same in every revision, so a query saved last year still names the same thing.
- **For people.** Each entity also has a name and a generated display path, such as “Main / Level 2 / AHU-3 / Supply air temperature”. Paths are for reading and search. Nothing stores a path as a reference.

Some building management systems (BMS) identify a point by its path, so a rename can break a link. Here the path is a label and the id is the reference.

A replaced controller keeps its points’ ids once a person confirms the replacement (AIO-8). A point that truly is a different measurement gets a new id, and the old one is retired. A point’s pt\_ id is minted by the point layer at import, before it is enabled, so a proposed fact can name an imported point that is not collected (AIO-8). The id register (AIO-109) also carries kinds for claims, alarms, alarm rules and classes, fault cases, work items, proposals (`pr_`, the API record that wraps a validated plan for another person to approve, AIO-18), facts (`pf_`, one row that says a class, an owner or a relation; it keeps its id from the proposal on, whatever is decided) and demand events; a history series is the point id plus its epoch number and has no prefix of its own.

## Classifying imported points

A scan gives thousands of points named like `AHU3.SaTmp` and little else. Classification turns each one into a class, an owner and its relations. This is the slow part of every commissioning job, so it gets the most design attention here.

### Proposed and accepted

A **proposed fact** is a class, owner or relation row that waits for a person to accept or reject it. It is a row of the site configuration like any other, so it comes in a draft and stays in the published revisions for as long as nobody has decided. Its id is `pf_`, and an accepted fact keeps that id as its provenance. (Corrected on 2026-12-27; the text said that a proposed fact lives in a draft only.) A person reviews proposed facts in the workspace's classification review (AIO-249), one at a time or in bulk by template. A proposed fact is not a proposal in the API's sense. A `pr_` proposal (AIO-18) wraps a validated plan of any change for another person to approve. The bind request's `proposals` field and its "one proposal per input" are the engine's words for candidate points, and they are not proposed facts either.

Every class, owner and relation row carries a status and a source.

| Field | Values |
| --- | --- |
| Status | proposed, accepted, rejected, retired |
| Source | person, template, naming rule, device profile, tag mapping, file import, agent |
| Basis | The evidence it rests on: the device facts read, the rule or template that matched, the file row |
| Who and when | The person who accepted or rejected it, with the time |

A proposed fact is shown in the workspace, marked as proposed. It is never sent to the binder, never written to the published graph and never used to choose a command target. Only acceptance changes that.

**What becomes of a fact** (design lead, 2026-12-27, AIO-709). Each act is a change in a draft and takes effect with its publish.

| The fact is | Accept | Reject | Retire |
| --- | --- | --- | --- |
| Proposed | Accepted | Rejected, with a reason | Refused: reject it |
| Accepted | Nothing changes | Refused: retire it | Retired, with a reason |
| Rejected | Accepted: a person may change their mind | Nothing changes | Refused: it never counted |
| Retired | Refused: propose it anew | Refused: propose it anew | Nothing changes |

- **Proposing** the same again from the same source with the same basis changes nothing while the fact is proposed, accepted or rejected, so a source does not bring back what a person has rejected. From another source, or with another basis, it is a fact of its own. Of facts that say the same only one can be accepted, and a point has one accepted meaning and one accepted owner at most. After a retirement it is a new fact with a new id.
- **What a fact with a `pf_` id says never changes.** Another class, owner or meaning is another fact, and the old one is retired in the same draft. The same holds for the source and the basis. A draft can be older than a rollback, so a plan compares the row with the head as well.
- **Who decided and when** stand in the row, because the history of a large model reaches only some twenty revisions back in one read. Only a person with an id decides. The plan looks at who changed the row in the draft, and at who made the draft when it is a rollback. This holds for every row that a draft makes accepted, rejected or retired, a new row among them, so a new unit that says `accepted` at once is no way around it.
- **The right for it** is Accept, at the place of the thing, from v0.4 on ([settings-and-rights.md](settings-and-rights.md), “The rights register”). It is asked beside the right that the publish needs. Where an apply from text changes a status, `decided_by` and `decided_at` are the person who applies and the time of it, whatever the text says.
- **A building, a space, a unit and a group** are found by their own id and go through the same states. The parent, or the space of a unit, is a field of the row and is decided with it. Once the row is accepted, only a person changes such a field. A retired one comes back only under its old id (“Identity”).

**A fact whose point is gone** (design lead, 2026-12-27, AIO-708, AIO-709). A point can leave the site while facts name it: the node file drops it, or a draft takes it away. Nobody has decided anything about these facts then, so they stay as they are.

| While the point, or a device that a fact names, is not there | What holds |
| --- | --- |
| Reading | The fact counts for nothing: it is not in the read of accepted facts, in the graph or in a request to the binder. Neither is a fact that names such a fact, such as a derivation over such a population |
| Starting and publishing | It is no finding, and no start is refused for it. The plan and the log of the start name it |
| Accepting or proposing | Refused, because nobody can look at the point. An apply from text leaves out such a row that the head does not have, and names it |
| Rejecting or retiring | As in the table above |
| The rules of a publish over facts, such as one accepted owner at most | They hold as if the point were there. Without that, its owner could be retired alone, and the start that brings the point back would find a meaning without an owner |
| The point comes back under its id | The fact counts again |

A binding never rests on such a fact by its own point, because no publish takes away a point that an input names. One that rests on a pairing, a population or a derivation is undercut when that stops counting.

A proposed fact carries its reason in words, such as “object name matches rule 14, unit is degrees Celsius”. It carries no confidence percentage. A reviewer can check a reason; a score only invites a threshold.

### The steps

1. **Evidence.** The scan stores what each device offered: object name, description, object type, unit, state text, commandable or not (the `device_fact` table of AIO-8). Haystack tags and the names in an existing BMS arrive the same way.
2. **Narrowing.** Kind, unit and direction rule classes out before anything is guessed. A read-only analog input in degrees Celsius cannot be a command or a status. This step uses the class’s Brick ancestors (`Sensor`, `Setpoint`, `Command`, `Status`, `Alarm`, `Parameter`) and its quantity.
3. **Proposers.** Each one writes proposed facts and nothing else.
4. **Review.** A person works a list grouped by equipment, accepts, corrects or rejects.
5. **Checks at acceptance.** The class exists in the pinned vocabulary. Its kind agrees with the point’s kind and direction. Its quantity agrees with the unit. The owner exists and is accepted. A failed check blocks acceptance and says why.
6. **Publish.** Accepted facts take effect with the next published revision.

### Proposers

| Proposer | Works from | Available with AI off |
| --- | --- | --- |
| Device profile | A known controller model: object 3 of this VAV controller is the damper position | Yes |
| Equipment template | An equipment class with its parts and expected points; applied to a device or a group of points | Yes |
| Naming rule | A site’s naming pattern, written as schema-checked text: `*.SaTmp` means supply air temperature sensor | Yes |
| Tag mapping | Haystack tags on an imported point | Yes |
| File import | A Brick Turtle file or a spreadsheet from a previous integration | Yes |
| Agent | All of the above plus the device facts, through the API | No |

When two proposers disagree, both proposed facts are shown and neither wins.

### Equipment templates

A template is the main tool. It names an equipment class, its parts, the points each part should have with their classes, and the relations to create. Applying “single-duct VAV box with reheat” to 40 controllers of one model creates 40 equipment rows and proposes every point’s class at once.

Templates are schema-checked text files kept with the site’s configuration. The first set is generated from the library’s point dictionaries: 15 families, each naming an equipment class and its expected points. So a template lines up with what the library’s rules will later ask for.

A site writes its own from v0.10.1 (owner, 2026-12-24, AIO-1187): a copy of a generated one, or one made from a finished unit. A template may name a site type; its proposals then carry the released class and the type.

Bulk acceptance is by template. A person reviews one unit closely, then accepts every unit where the template matched with no exception. Units with a missing point, an extra point or a failed check stay on an exception list and are handled one at a time.

### What still needs a person

Relations are the hard part. No scan says which air handler feeds which VAV box, or which zones form a complete population. Naming rules can propose them when names carry the answer (“VAV-3-12” under “AHU-3”). Otherwise a person draws them, or imports a schedule from the drawings. A population is accepted only when a person attests that it is complete, and the attestation is dated.

### With AI off and with AI on

With AI off, classification runs on profiles, templates, naming rules, tag mapping and file import, reviewed in the workspace. Nothing in the path needs a model.

With AI on, an agent reads evidence and the current model through the API, and writes proposed facts into a draft marked with its identity. It is one more proposer. An agent may not accept: the owner decided on 2026-12-19 that only people accept.

## Haystack tags

The Brick class is the one stored meaning of a point or a piece of equipment. Haystack tags are evidence on the way in and a generated view on the way out. The node never stores two meanings that can disagree.

### Coming in

When the Haystack driver imports a point, its tags are kept as device facts, on the same terms as a BACnet object name (AIO-8). The tag mapping proposer reads them:

- A marker set such as `discharge air temp sensor` proposes a class. Haystack says “discharge” where Brick says “supply”, and there are many such differences, so the mapping is a reviewed table and not a rule of thumb.
- `equipRef`, `siteRef` and `spaceRef` propose the owner and the location.
- `unit` and `kind` feed the narrowing step.

BMS products that serve Haystack tags come in by the same route.

### Going out

Every accepted entity has a generated tag set:

- The markers Brick itself associates with the class. The pinned Brick file carries these as `hasAssociatedTag` on its classes, and the `oco:` extension declares them for its own classes too.
- `id` from the stable id, `dis` from the name, and `siteRef`, `equipRef`, `spaceRef` from the relations.
- `unit` and `kind` from the point.

The set is derived on read. It is never edited. To change a tag, a person changes the class or the relation it comes from.

Brick’s associated tags follow Haystack’s style but are not a guaranteed match for the current Project Haystack definitions. A correction table shipped in the vocabulary pack closes the known gaps. How large that table needs to be was not measured.

The view itself is in the first release because the workspace’s filter language uses it. From v0.17 Integrate the node also serves it to Haystack clients, read only, on the API listener (owner, 2026-12-20 and 2026-12-22, AIO-531); the API note, “Haystack as an external interface”, has the operations and bounds. The same issue serves the published revision’s graph as Turtle through the API (“Two query paths”). Both views leave out site tags, which can name tenants and scope permissions, and site types, which mean something to one site only; a `siteTag()` or `siteType()` test is refused on the Haystack route.

### Site types

Brick and the extension do not name every machine in a building: a glycol feeder, a snow melt loop, a pool unit. From v0.7.1 a site may name its own kinds of equipment and points, each as a narrower kind of one released class (owner decision, 2026-12-24, AIO-1185; it replaces the answer of 2026-12-19 that a site may not define its own classes). A released class is one that the pinned vocabulary pack holds.

**The rule.** A closed list of readers may choose by a site type: lists, saved views and the filters in them, search, reports, the templates of pages, alarms and equipment, and the scope of an alarm rule. **Every reader that is not in this list reads the released class**, a new one too, such as settings by class, retention, sensor tolerances, test scripts and sets of fault rules. So a glycol feeder that is a kind of pump is read by the fault rules for pumps, and its page, its lists and its alarm rules can say “Glycol feeder”. `siteType()` is refused in a schedule target and in a grant, with the reason; a tag may stand in both.

| `site_type` | Meaning |
| --- | --- |
| id | `ty_` and a ULID. It names no site, so a type that a file carries to another site is still the same type |
| kind | Equipment or point |
| key | What a filter writes, such as `glycol-feeder`. Fixed once made |
| name, meaning | A label, and one sentence on what the thing is |
| parent | One released class of the same kind, never another site type, an alias or a retired class |
| lifecycle state | Proposed, in use or retired |

- **Always beside its class.** An equipment or point meaning row may name one site type, and only one whose parent is among the row’s accepted classes. The class rows stay the stored meaning. The check runs at acceptance and again at publish. It is needed because nothing else would notice: in a trial on 2026-12-24, a unit that had only a site type was refused by the binder, but passed the graph’s shapes unchecked, since no shape applies to a class that nobody released.
- **Who reads what.** The binder request, fault rules, sequences, derived points, recording defaults, normal bands and command limits read the released classes and are not told of the type. A list that protects something reads them too, and a site type may add to it but never take from it: whether an agent may command a point is a person’s answer on the point itself, which a new class or type takes back ([command-authority.md](command-authority.md), “Points that agents keep off”). Where a type has no template of its own, the released class’s is used.
- **Making one** starts at a class search that found nothing. The page shows the nearest three released classes first, then asks which one the thing is a kind of, and says what follows: “Rules read this as Pump. 2 rules look for pumps.” If no rule should read it, the person picks a general class, such as `Equipment`. The page then says what is lost: no fault rule watches it, no list of protected roles knows it, its sensors get no tolerance and its points no normal band of their class, and agents stay off its points until an Administrator opens each one alone.
- **Close names.** A name is compared after case, spaces and punctuation are taken away. One that then equals the name of a released class, another type or an own word is refused, and the page names what it equals. One that differs by one or two letters, or has the same words in another order, is answered with that class or type first, and the person may go on. Site tags use the same measure among themselves.
- **Who.** To make a type, to change its parent and to put it on a unit or a point are facts that need the Accept right, wherever they come from: in a bulk edit, a returned sheet, a template or a file each is a proposal until a person accepts it. So no draft that holds one is an agent’s to publish. From v0.11 an agent may propose a type, with a reason that names the nearest released classes and says why each does not fit; a proposal without one is refused. Only a person accepts it.
- **Changing the parent** changes what rules read, so it is a binding basis change. The plan names every unit and binding it touches, and each unit’s new class is a proposed fact that a person accepts. The type and the classes change in one publish: the old parent’s row is retired there, a unit’s other classes stay, and no unit is ever without a class.
- **A unit whose class changes** to one that does not fit its type loses the type in the same draft, and the plan says so.
- **Leaving a type.** One act takes it off its units, which keep their released class. When a later pack has the class at last, one act proposes that class for every unit of the type, a person accepts, and the type is retired. Ids, history and pages stay. When a pack renames a parent, the type follows the same migration table as any class (“Moving to a new Brick or extension version”). When it retires one with no successor, the type counts for nothing, with the rows of that class, until it has another parent. The review list shows which units have it, so that one act can give it a new parent. A type is not retired while an alarm rule’s scope selects by it; the refusal names the rule.
- **Outside the node.** The served Haystack and Brick views show the released class only. A person who exports the model may ask for the site’s types too: each is written as `urn:kelva:type:` and its id, under its parent, marked as the site’s own, and every unit still carries its released class. An imported file’s unknown class becomes a proposed site type when the file itself places it under a released class of the same kind (AIO-289).
- **Still closed to a site:** a new relation, a new unit, another parent for a released class, and a new function for derived points. Each would change what a rule computes.
- **Bounds, proposed.** 200 types a site, 64 characters for a name, 500 for the meaning.

A class that other sites need too still belongs in the ontology repository. The page writes a request for it that a person can copy: the proposed name, the parent, the meaning, the unit or quantity, and why the nearest classes do not fit. The text holds no name, address or id from the site, the person reads and may edit it, and the node sends nothing (AIO-1188).

### Site tags

A site also needs labels that say nothing about what a thing is: a cost centre, a maintenance contract, “critical”. (A tenant is a record with dates, not a tag: “Tenants” above.) These are site tags. They are searchable, they group lists, and they can scope a permission. They are never read by the binder and never change what a point means.

**A tag is declared once before it is used** (owner decision, 2026-12-24, AIO-1186, v0.7.1). Free text would soon hold “critical”, “Critical” and “crit”, and a list by one of them would leave units out without saying so. The first use asks for the declaration in the same step, so it costs a few seconds.

- **The declaration**, `site_tag`: an id (`tg_`), a key that is fixed once made, a name, an optional meaning, what it applies to (space, equipment, group, point), and its value: none, one of a fixed list, or a short text.
- **One spelling.** A key or name that differs from an existing one only in case, spaces or punctuation is refused, and the existing tag is named. A tag that is not declared, or a value outside its list, is refused wherever it comes from: the workspace, a bulk edit, a returned sheet or the site directory.
- **Retiring a tag**, or removing a value in use, names each unit, saved view and scope that reads it. It is refused while an alarm rule, a schedule target or a grant reads it. A tag is in use or retired, and the key of a retired tag or type stays taken. A saved view that still names one opens with an error that says which, never with an empty list.
- **Bounds, proposed.** 200 tags a site, 50 fixed values a tag, 16 tags on one entity, 200 characters for a text value.

### A site’s own word for a class

A site may set one word of its own for a released class, such as “RTU” for a rooftop unit (AIO-1186, v0.7.1). Pages and lists show it, search finds both, and the released name stays beside it on the class’s page and in the picker. It is a label: no filter, rule, export or served view uses it. Only a person sets it, in at most 64 characters, and by the measure for close names it may not equal another class’s name, a type’s name or another own word: “Boiler” on a chiller would mislead whoever reads the page.

### What a label may move

A type that a person has accepted, a tag and a word are labels, and a label change is saved in one action. But a filter may select by a type or a tag, so putting “critical” on a unit can move it into an alarm scope. What counts is what the change **moves**, not what it could move. The publish step computes it like any other impact:

- If the change moves something into or out of an alarm rule’s scope or a schedule target, the plan names it. It is then a binding basis change and no label change, so an agent cannot publish it on its own. It flags no binding and asks for no choice between hold and run, since no binding reads a type or a tag. What “Impact” says about an active Critical alarm that a publish would end holds here too.
- If it moves something into or out of a grant’s scope, which only a tag can, the change is of the authority class ([configuration-identity.md](configuration-identity.md), “Change classes”). No release has such a scope yet; the rule holds for the first one that does.

Alarm rules and schedules are operated outside revisions, so what they select can change between the plan and the publish. The schedules service therefore answers the same question as the alarm service (“Impact”), at the plan and again at the commit. No answer refuses the publish, and a class that comes out differently at the commit sends the change back to be planned again. Notification routes offer neither a type nor a tag to select by ([notifications-escalation.md](notifications-escalation.md)).

## Revisions and change history

The model changes in drafts and takes effect in published revisions.

### Drafts and revisions

| Thing | What it is |
| --- | --- |
| Change | One edit to one row: who, when, the value before, the value after, the source, a reason |
| Draft | An open set of changes with an author and a title. Several drafts may be open at once |
| Revision | A published draft: a number in the node’s one site revision stream that only goes up, a time, the publisher, a summary, the vocabulary pack it was checked against, and the digest of the model section |

Publishing checks the whole model, not only the changes: every classified point has an accepted owner, a point has one accepted meaning and one accepted owner at most, two accepted classes of one thing can both be true, no class that the draft proposes or accepts is missing from the pack, an accepted fact names only things that are accepted, no population has a retired member, no unit, space or group is inside itself, no device is placed in a retired space. A point that is not there any more counts here as if it were (“What becomes of a fact”). Each draft can be right alone and break one of these together with another, so the plan and the publish look at the site as it would be. Two open drafts may touch the same row: the plan names it and blocks nothing. A plan that was made before the other draft was published is refused at its publish and made again; one that is made afterwards goes through. A failed check blocks the publish and lists the rows; the one exception, a finding that the head has already on a row that carries how people reach the node, is in [configuration-identity.md](configuration-identity.md), “The confirm window”, and none of the checks named here falls under it. A start is not refused for a finding on a fact that the head has already, as after an update with a new check (“A start and the facts of the model”, in the same section). The owner check applies to a classified point, one with an accepted class: it must have an accepted owner or the publish is blocked. An enabled point with neither an accepted class nor an accepted owner never blocks a publish; it stays on its device page and in Drivers › Unplaced ([device-onboarding.md](device-onboarding.md)).

A revision is immutable. The node keeps every revision’s change list, and stores the model section in parts of canonical JSON, with the section's digest over the list of parts ([configuration-identity.md](configuration-identity.md), “Site revisions”). Two nodes holding the same digest hold the same model. Those records are the content of the export and the backup, and what a later portfolio service would collect. A section is read part by part or record by record, because a large one is far bigger than any one document that the node reads.

Undo is a new draft that reverses a revision’s changes. There are no branches in the first release.

### What needs a draft

Everything goes through a draft, so there is one history. Edits that change no meaning (a name, a description, a site tag, a floor plan position) can be saved with one action that drafts and publishes together. The publish step decides which kind an edit is by computing its impact, not by trusting the screen it came from (“What a label may move” says when a type or a tag is more than a label). A site type on a unit is a fact that a person accepts first (“Site types”).

### Impact

Before a publish goes through, the node works out what it touches:

- **Bindings.** Each binding records what it relied on, its basis, in a `binding_basis` table. If the revision undercuts a binding (“When a binding needs rebinding” says what is in the basis and when that is so), it is listed. The basis cites the site revision number and the model section digest it was built from. The plan’s token carries a digest of this list. A publish works the list out again and is refused when it is another one. It also notices a binding that was saved while it was at work, so nobody publishes over a binding that they were not shown.
- **Derived points.** A changed population or source changes what a derived point computes.
- **Applicability.** Rules that could bind before and cannot now, and the reverse.
- **Saved views, alarm rules and schedules** that name a retired entity, or whose scope or target a type or a tag change moves. For alarm rules the plan also names each active Critical alarm the publish would end, and the publish is refused unless the person holds the Shelve Critical right (AIO-986, v0.5; [alarms-events.md](alarms-events.md)). `kelva-model` does not depend on the alarm service: it declares the small interface it asks, the alarm service answers it, the schedules service answers the same way for its targets, and `kelva-node` wires them. If the answer does not come, the publish is refused, never let through unasked.
- **Unit values** that a running deployment reads, with the old and new number; one taken away while it is read blocks the publish (“Values for each unit” above).
- **Open tenancies** on a space or meter the revision retires, which block it (“Tenants” above).

The list is shown to the publisher. Nothing in it is fixed up automatically.

### How a change reaches running control

A publish never reaches into a running engine instance. A deployment runs on its own immutable binding revision (AIO-31), which names point ids, not classes. So renaming, re-homing or relabelling cannot change what a running sequence reads.

When a publish does undercut a binding, for example a point reclassified from supply to return air temperature, the binding is marked “needs rebinding” (next section). Rebinding makes a new binding revision, which goes through the normal path: shadow first for a sequence. A fault rule starts fresh with it when its point or the point’s device is bound to another thing than when the run began, because the mark goes away and the state would still rest on readings of the old one (design lead, 2026-12-25, AIO-731).

What the affected deployment does in the meantime was decided by the owner on 2026-12-19: fault rules and shadow sequences keep running with their results flagged; for each active sequence the publisher must choose, at publish time, between holding it and letting it run until it is rebound. There is no silent default for a sequence that is commanding equipment.

The engine’s own rule points the same way. Its binder documentation says a host must suspend use of a plan when site facts change, and decide and prepare again.

### When a binding needs rebinding

(Design lead, 2026-12-27, AIO-203, AIO-730, AIO-731. Tried with small programs from many states, with two open drafts, starts that were cut off and bindings saved during a publish.)

A binding is undercut for one of two reasons: something that it rests on is another thing now, or its check does not pass any more.

- **What it rests on, its basis,** is for each input: the point and its device, by the fields whose class is binding basis ([configuration-identity.md](configuration-identity.md), “Sections of the site configuration”), and the meaning, class and owner of the point that were accepted at the time, each by its `pf_` id. A name is not in it, because it is a label. An address is in it only where the driver has nothing else to hold the device to. A binding that the binder decided (v0.10) also rests on the edges, pairings, populations and derivations that the decision used.
- **The check** is the one that a binding has to pass when it is made (“Binding by hand”), asked again on the head as it would be: kind, unit, range, refresh, the quantity, the class, that the owner is the unit, one of its parts or an equipment from which an accepted `feeds` leads to it, and that the unit itself is not retired or rejected. It looks at every fact that counts now, also at one that was accepted after the binding, and each has to fit. A meaning, class or owner that is missing does not fail it when it is asked again: the node file cannot state one, and one that was there when the binding was made is in the basis.

| What changes | The binding |
| --- | --- |
| The point is another object or property, or is on another device; the device is another one | Undercut |
| The address of a device that the driver holds to its identity, as on BACnet | Not undercut |
| The address of a device whose driver has nothing to hold it to, as on Modbus | Undercut |
| The meaning, class or owner that it rests on is retired, replaced or counts for nothing, as a class that a new Brick version has no successor for | Undercut |
| The point’s unit, range or refresh, so that the check does not pass any more | Undercut. The input takes no value with the wrong unit, so the rule does not decide |
| A meaning, a class or an owner is accepted later, and the check does not pass with it, as for a point that turns out to be another unit’s | Undercut |
| The parent of a unit or a `feeds` changes, and the owner of the point is not the unit’s any more | Undercut |
| Any of the last two, and the check still passes | Not undercut |
| The unit that the program is for is retired | Undercut, every input of it. A unit that is in no model yet, or only proposed, is no reason |
| A name, the space of a unit, or a range that still fits | Not undercut |
| The point is taken away | Not possible: the publish is refused while an input names it |

The mark is operating state of the node, and is in no revision itself. It holds every reason, each with the revision that brought it. A publish writes it in its own transaction.

| The binding is | What happens | Then |
| --- | --- | --- |
| Not marked | A publish undercuts it | It is marked with every reason |
| Marked | Another publish undercuts it for another reason | That reason is added, and the first ones stay |
| Marked | A publish or a rollback puts right what undercut it | The mark stays, because somebody has to look at it |
| Marked | The node restarts | The mark stays |
| Marked | A person makes a new binding revision, also one with the same point | The new one takes over no reason, and a later start with the same file keeps it |
| Marked | The node file names another point for the input, and a start takes it | The new one takes over no reason |
| Marked | The node file names another unit for the program with the same points, and a start takes it | The new one takes over the reasons about the meaning and the class, and none about the owner or the unit |
| Marked | The node file gives the same point another object or device, and a start takes it | The new one takes over the reasons about facts of the model and no others. The file says nothing about facts, so nobody has looked at them |
| Marked for something about the point or its device, and made by the node file | The file has the point again as the binding has it, and a start takes it | A new one all the same, which takes over the reasons about facts of the model and no others. Whoever wrote the file has looked at the point |

Every new binding is compared with the head when it is saved, and is marked at once for what is found. So it makes no difference which reason came first.

A mark for a fact on a binding of the node file cannot come about before somebody can end it: accepting a fact and binding by hand both get their operations with v0.5.1.

**When a start makes a new binding.** It compares what the file says with the newest binding and with its basis, not with the start before. So a point under the same id that is another object makes a new binding, and a start that died between its publish and the new binding is put right by the next one. That holds too when the edit was taken back in between: a binding of the file that is marked for something about its point or its device is made anew, although its basis is right again. A binding that has no basis at all, because v0.3 or an older build wrote it, counts as different. So the first start of v0.3.1 makes a new one with a basis, and no rule is flagged for the update. A basis that is there and cannot be read is a reason for a mark. v0.2 saves nothing while program, equipment and points are the same, so this is new work (AIO-203).

**A publish and a binding at the same time.** A publish reads, works and then writes, and so does the call that saves a binding. The transaction of a publish compares the number of the newest binding revision with the one that its list was made from. The one that saves a binding compares the number of the head with the one that the check was made on. When it is another one, nothing is written and the work is done once more, and a second time it is refused as busy. A publish whose list has become another one is refused and planned again.

At each start the node compares every binding in force with the head and adds each reason that its mark does not have. No fact of the model keeps a node from starting: a binding of the node file whose point has a meaning that does not fit is marked and not refused, and a fact about a point that the file has dropped and a finding on a fact that the head has already are named in the log.

## The generated graph and the vocabulary pin

### The graph

On every publish a generator walks the accepted rows and writes RDF triples for the new revision. They are loaded into Oxigraph beside the vocabulary, and the node switches readers to the new graph in one step. The graph holds nothing the tables do not, so it is rebuilt from the tables at start-up and never backed up. Oxigraph runs as an in-memory store, and the generated graph is checked with SHACL before readers switch to it (amendment of 2026-12-20).

| In the graph | Not in the graph |
| --- | --- |
| Each entity’s class, name and stable IRI | Live values and history |
| Part, point, feeds, location, membership and metering edges, written in both directions | Proposed or rejected facts |
| Each point’s unit as a QUDT unit and its quantity | Protocol addresses, unless export asks for them |
| Site tags; a site type beside the released class, never in its place | Pairings, populations, derivations and tenants, which are host facts with no Brick term |
| The revision number and digest, on the graph itself | Drafts |

The node runs no reasoner. Inverse edges are written out by the generator. A question about subclasses (“every temperature sensor”) is answered by a SPARQL property path over the loaded vocabulary, or, on the hot path, by a stored class closure table.

An export for another tool can add each BACnet point’s object reference using Brick’s external reference terms, which the pinned file includes. That is an export option, not part of the default graph, because addresses are a site’s network map.

One measurement exists, from archived prior work: Oxigraph loaded a 20,000 point site in about 0.9 seconds and 100 MB (October 2026, not re-run). It has not been measured on the target hardware. If a large site makes a full rebuild too slow, the generator can write only the changed entities; the first release rebuilds in full.

### The vocabulary pack

The node ships one vocabulary pack, compiled into the binary and checked by digest at build.

| Part | Version | Source of the pin |
| --- | --- | --- |
| Brick | 1.5.0, with RealEstateCore 4.0 inside it | open-control-ontology `pins/upstream.json` |
| `oco:` extension | v0.1.0, `dist/brick-extension.nt` | open-control-ontology release; the library carries the same bytes |
| QUDT units and quantity kinds | 3.3.0 | open-control-ontology `pins/upstream.json` |
| Equipment index | 442 subclass edges from Brick and `oco:` | The engine’s binder, which ships its digest |
| Class closure, tag correction table, unit map | Generated or written for the node | The node repository |

The node does not choose these versions freely. The binder inside the pinned engine accepts one equipment index and refuses any other, and that index is built from exactly Brick 1.5.0 and the `oco:` extension at v0.1.0. The library’s rules were verified against the same pins. So the chain is: the node pins an engine commit and a library commit, and those fix the vocabulary. A node build that mixes versions fails at build time.

### Moving to a new Brick or extension version

A new pack arrives only with a node release that also moves the engine and library pins. On update:

1. Every class in the model is looked up in the new pack. A renamed or replaced class follows a migration table shipped with the pack: its rows get the new name and keep their id, who decided them and when. This is the one case in which a fact says another word than when it was decided, and only the update makes it.
2. A row whose class has no successor stays as it is and counts for nothing, like a fact whose point is gone (“What becomes of a fact”), because the update decides nothing for a person. A binding that rests on it is marked. A person then accepts another class and retires the old one. A site type under such a class counts for nothing either, until it has another parent. All of them show up on the review list, with the units that have the type.
3. The result is published as a new revision that records the new pack.
4. Every binding is decided again, as part of the requalification pass a node update already runs (AIO-64).

Each revision records the pack it was checked against, so an old revision can always be read with the vocabulary it was written for.

### RealEstateCore and 223P

RealEstateCore comes inside Brick 1.5.0 and is used for sites, buildings, levels, rooms and zones. No separate pin is needed.

ASHRAE 223P is not part of the first release’s model. The library’s point dictionaries carry 223P patterns as descriptions, pinned to a public review draft, and the ontology repository lists 223P alignment as planned work. The node stores no 223P data. When an alignment exists, a 223P export can be generated from the same tables, as the Brick graph is.

## Binding: how rules and sequences find their points

The engine’s binder, `oce-bind`, answers one question per required input: which point, if any, can be justified? It reads three byte inputs and opens no file: a request in the `oce/bind/v1` shape, the program’s CXF, and the equipment index. The node builds the request from the site model. This section is the answer to AIO-61.

### Where each part of the request comes from

One request covers one program revision on one piece of equipment.

| Request part | Built from |
| --- | --- |
| `scenario`, `bundle`, `root`, `cxf_sha256` | The deployment being prepared and its program revision (AIO-31) |
| `index_sha256` | The vocabulary pack |
| `sources` | The library commit, paths and digests stored with the program revision: its CXF, card and point dictionary |
| `triples`: type | `equipment.class`, `point_meaning.class`, `space.kind`, `equip_group.class`. Released classes only: a site type is never sent, and neither is a subclass statement, for which the binder refuses the whole request |
| `triples`: hasPart | `equipment.parent`; `group_member` |
| `triples`: hasPoint | `point_meaning.owner` |
| `triples`: feeds | `feeds` |
| `host.scope` | The chosen unit, its site, the spaces it serves, its loop from `equip_group`, its device from the point layer |
| `host.uses` | One per required input, from the loaded program’s interface; the anchor and served scope come from the unit and its `feeds` rows |
| `host.domains` | Per candidate point: kind, range and state text from `point`; quantity from `point_meaning`; QUDT unit from the unit map |
| `host.constraints`, `host.pairings` | The program’s card constraints, and the site’s `pairing` rows |
| `host.service` | `feeds` rows, plus explicit yes or no service facts a person recorded |
| `host.populations`, `host.feedback` | `population` and its members, and whether each member has position feedback |
| `host.methods`, `host.derivations` | `derivation` rows |
| `proposals` | Empty for discovery; the point a person picked when they want one candidate checked |

The request includes only the neighbourhood of the unit: the unit, its parts to any depth, their points, the equipment and spaces one feeds step away in each direction, its groups, and the site. That should keep a request well under the binder’s limits of 4 MiB and 16,384 triples; no request has been built or sized yet. The binder does no inverse or transitive inference, so the generator writes each edge in the one direction the exchange defines.

The request bytes are built in a fixed order from one site revision’s model section, so the same section digest and program always give the same bytes. The request digest is an attribute of the binding revision, whose id is a minted bn\_ id (AIO-17).

### What counts as confirmed

Only accepted facts from a published revision go into a request. A proposed class or edge is left out entirely, so the binder sees a gap and refuses, which is the right answer.

The model can confirm facts about the site: this point has this class, this fan is part of this unit. It cannot confirm the library’s own claims. Where a rule’s point mapping is still tentative in the library, the binder refuses the input whatever the site model says. At library `15707e3`, which this note read, that is 203 of 367 fault input uses, and only 22 of 137 fault rules get a complete plan; the later commit `37b6f1f4` refuses 173 uses and gives 41 rules a complete plan. So for a while, binding by hand is the common path.

### Binding by hand

When the binder refuses an input, a person may pick the point (owner decision, 2026-12-19). The binding row in the point layer records how it was made. The site model adds:

- The binder report that refused, kept with the request bytes, so the refusal reason stays on record.
- The person, the time and their stated reason.
- The checks that still ran and passed: kind, unit, range and refresh; that the point’s network stays within its request budget (driver binding, “Request budgets”); that the point has an accepted meaning whose quantity is that of the unit, and no class that cannot be true beside the one the input asks for; that it is owned by the unit, one of its parts or an equipment from which an accepted `feeds` leads to the unit; and that the unit is not retired. An input that names no unit takes the one that the person states.
- The same `binding_basis` rows as a binder-made binding, so a later model change marks it for rebinding in the same way.

Until v0.5.1 the node file binds, and it cannot state a meaning. Its bindings read “meaning not confirmed” for as long as the point has no accepted meaning. That is worked out from the head and stored nowhere.

A hand binding is offered for review again whenever the library pin moves, because the binder may now be able to decide it. Outputs are bound by hand in the first release; the binder decides inputs only.

### Bulk binding

Binding one program to many similar units runs the binder once per unit over a selection, such as every accepted unit of one class or every unit made from one template. The result is one table:

- Units with a complete plan, grouped by identical decision pattern, accepted together.
- Units refused, grouped by reason: a missing point, two candidates, a wrong unit, an unproven population.

The refused units are the exception list. A person fixes the model and runs them again, or binds one unit by hand. Bulk never binds by hand (owner decision).

### Applicability

Before anyone asks for a binding, the node can say which rules could run where. For each program in the pinned library and each accepted unit whose class fits the program’s equipment class, it runs the binder against the current revision and stores the outcome: complete, or refused with reasons. The table is refreshed on publish and when the library pin moves.

This gives the workspace a coverage view: of the library’s rules, how many bind on this site, and for the rest, whether the gap is in the site model (fix it here) or in the library (a tentative mapping). It is also the worklist that tells an integrator which missing fact unlocks the most rules.

### What the binder does not need

The binder never touches Oxigraph, SPARQL or the generated graph. Its request is built from the typed tables. A fault in graph generation cannot change a binding.

## What people and agents see

### Two query paths

| Path | Reads | Serves | Limits |
| --- | --- | --- | --- |
| Typed | SQLite tables, the class closure, a full-text index over names, descriptions and tags | The workspace, navigation, search, point pickers, the binder request, alarms and schedules that select by class or location | Indexed lookups only; this path is always on |
| Graph | The published graph in Oxigraph | SPARQL for data specialists and agents, questions that follow long chains of relations | Read-only, with a time limit and a row limit per query; may be switched off on a small device, and is off by default on the edge class if AIO-205 measures more than 200 MB at 5,000 points (performance budget, finding 7) |

Nothing the node needs to run depends on the graph path. If Oxigraph fails to load, control, faults, alarms and the workspace keep working, and the graph endpoint reports that it is down.

Live values are in neither path. The API joins them by point id from the point layer’s latest-value table.

The Turtle export of a published revision is on neither path (amended 2026-12-20, AIO-531). The same generator writes it from the typed tables on the first request after a publish, into the node’s cache directory: never backed up, removed at the next publish or a node update, so the rule that the graph is rebuilt and never backed up still holds. It needs neither Oxigraph nor the graph path. If the revision’s generated graph failed the SHACL check at publish, the last revision that passed is served and marked stale; its file is kept until a newer revision passes, since the typed tables cannot rebuild it, and if it is gone no graph is served; where no check ran because the graph path is off, it is marked unchecked. The API note, “Haystack as an external interface”, has the operation (`model.graph`) and its bounds.

### Navigation

Three trees are generated from the relations, so nobody builds them by hand:

- **By location:** site, building, level, room, then the equipment in it and its points.
- **By system:** what feeds what. Plant, air handler, terminal unit, zone.
- **By network:** network, device, point, from the driver tables. This is the tree an integrator starts in.

Some BMS products ask an integrator to build a navigation file or a tag-based hierarchy. Here the first two trees appear as soon as relations are accepted. A site can save its own views, each a stored filter and a grouping; that can follow the first release.

### Search and filters

Search covers names, descriptions, classes with their site’s own words, site types and site tags. Beyond search there is one filter language for lists, saved views, alarm scopes and permission scopes: Haystack filter syntax over the generated tag view, extended with a class test that includes subclasses, `siteTag(key)` for a declared tag and `siteType(key)` for a site type, which a schedule target and a permission scope refuse (“Site types”). An example: `point and temp and sensor and equipRef->ahu and siteTag(critical)`. A class test finds a unit through its released class, whether or not it has a site type. A key that the site has not declared is refused with the nearest one named, never answered with an empty list (AIO-207). Integrators already know this syntax, and it stays readable in a configuration file.

The exact grammar and the resource shapes belong to the API note (AIO-18). This note asks only that the API use one filter language everywhere.

### A model that explains itself

Every accepted fact can answer “why do you believe this?”: its source, its basis, who accepted it and in which revision. Every point can answer “who uses you?”: its bindings, derived points, alarms and views. These two questions are what make a wrong classification findable before it becomes a wrong fault or a wrong command.

### Agents

An agent uses the same API, through MCP. It can read the model and its history, run filters and SPARQL, read the applicability table, and write proposed facts into a draft that carries its identity. With AI off, none of that surface is needed and nothing else changes.

### Rights

Reading the model, editing a draft, accepting proposed facts and publishing are four separate rights. A site can let a junior technician classify and require a lead to publish. The rights are enforced by the one permission check, on Cedar (AIO-113).

## What the node takes from open-building-model

open-building-model is a separate, paused repository (owner decision, 2026-12-18). It describes a pipeline: evidence records, a proposed mapping, human review, an accepted site model snapshot identified by a digest, validation, and rule binding. Two pieces exist: the evidence record format with its crate `obm-evidence`, and `obm-profile`, a pin of three Brick 1.5.0 files. The snapshot, validator, mapper and binding are planned and unbuilt.

| Piece | State there | Recommendation for the node |
| --- | --- | --- |
| The pipeline shape: evidence, proposal, review, accepted model, binding | Described | Take it. It is the shape of this note |
| Point id form: `pt_` plus a ULID | Specified | Take it, and extend it to the other entities |
| Four reading states: offered, not offered, failed, withheld | Specified and implemented | Take the vocabulary for `device_fact`. “Not asked” and “not there” mean different things to a proposer |
| Field text treated as untrusted: bounded, checked, hex when unsafe | Specified and implemented | Take the rule for every name and description a device supplies |
| One canonical encoding and a digest per document | Specified for evidence | Take the encoding, with a digest for each part and one for each section |
| `obm-evidence` crate | Complete, waiting to be frozen | Do not link it in the first release. The node’s evidence lives in its own tables. An export in that format can be added if another tool needs it |
| `obm-profile` pin | Pins Brick 1.5.0 only | Do not use. The node’s pack follows the ontology repository’s pins, which also cover the extension and QUDT |
| Rule binding | Planned | Do not wait for it. The engine’s binder exists and is the one the library qualifies against |
| Site model snapshot format | Planned | The node’s revision document takes its place. If a shared format is wanted later, it is specified in the library or the ontology |

In short: the node takes ideas and conventions and no code dependency (owner decision, 2026-12-19). The owner also set the direction for what comes after: open-control-library and open-control-ontology are the key places for this work, and the modelling tool can be absorbed into this project or into those two. So the planned snapshot, validator and mapper are not waited for. Their jobs are done by the node’s revision document, its publish checks and its proposers, and anything shared between hosts goes to the library or the ontology.

## Options rejected

| Option | Why not |
| --- | --- |
| The RDF graph as the working store | Decided against by the owner. Typed tables give checked columns, ordinary transactions and plain history; a triple store gives none of these without extra machinery |
| A generic entity and tag table, as Haystack servers and the rusty-haystack app use | Any tag can be attached to anything, so nothing can be checked at write time. The binder needs exact classes and explicit edges, not tag sets |
| Storing Brick class and Haystack tags side by side as two edited truths | They drift. One is stored, the other is derived |
| Accepting a proposed fact automatically above a confidence score | A wrong class on a point becomes a wrong fault or a wrong command. A score cannot be reviewed; a reason can |
| Live edits with no publish step | A half-finished re-homing of 40 VAV boxes would be visible to the binder midway. Some BMS products work this way and rely on the integrator’s care |
| Running a reasoner over the graph | Cost and surprise on a small device. The node writes the inverse edges it needs and keeps a class closure table |
| Letting a site add subclass edges to the vocabulary | The binder accepts one fixed equipment index and refuses site edges by design |
| Modelling ducts, pipes and connection points (223P style) in the first release | No rule or sequence in the library asks for it; `feeds` with a medium covers what they need |
| Waiting for open-building-model’s snapshot and binding | Both are unbuilt and the repository is paused. The engine’s binder exists |

## What this asks of the engine, library and ontology

The owner approved filing these on 2026-12-19. `OCE` and `OCL` issues are public, so each is written in technical terms only.

| Where | Ask | Why | Filed as |
| --- | --- | --- | --- |
| Engine | Ship the pinned equipment index bytes with `oce-bind`, or name who produces them | The crate exports the digest (`INDEX_SHA256`), but the bytes are a test fixture. A host must copy or regenerate them | A comment on [engine #1145](https://github.com/jscott3201/open-control-engine/issues/1145), which already proposes making the index an input |
| Engine | A supported way for a host to write an `oce/bind/v1` request: public types, or the JSON shape stated as the contract with fixtures | The node builds every request, and the request types are in a private module | [Engine #1245](https://github.com/jscott3201/open-control-engine/issues/1245) |
| Ontology | A migration record with each extension release: classes renamed, replaced or retired since the last one | Moving a site to a new vocabulary pack needs it | [ontology #34](https://github.com/jscott3201/open-control-ontology/issues/34), done on ontology development (#55): `dist/<module>.migration.json` lists renamed, replaced, moved and retired terms, applied release by release, oldest first. Not in a release yet (latest v0.1.0) |
| Ontology | For the derivation functions, a firm rule for eligible and missing members, and test vectors for the seven aggregate functions | Two hosts should compute `Max_Zone_Damper_Position` the same way. The README example and the function’s definition read differently on a missing member | [ontology #35](https://github.com/jscott3201/open-control-ontology/issues/35) |

A fifth ask in the first draft, a gate check that every `oco:` class declares its associated tags, was dropped: the ontology’s checking shapes already require it.

Already filed and relied on here: OCL-268 (confirm the tentative fault input mappings), OCL-269 (point classes for the two routines), OCE-1222 (binder decisions for outputs), OCE-1221 (stability of the leverage crates).

Follow-up work inside the platform, to be cut as `AIO` issues once the note is accepted: the template format and its generation from the library’s dictionaries; the revision document’s specification; the Haystack tag correction table; measuring Oxigraph on the target hardware; who computes derived points, to settle with the point layer and the fault service; the filter language, handed to the API note.

## Owner decisions needed

Each question goes to the owner as one decision card, in this order.

| # | Question | Recommendation | Answer |
| --- | --- | --- | --- |
| 1 | Do model changes take effect through drafts and published revisions, or live as each edit is saved? | Drafts and published revisions. Edits that change no meaning save in one action | Decided 2026-12-19: drafts and published revisions |
| 2 | Who may accept a proposed class or relation? | People only. Rules, templates and agents propose. People may accept in bulk by template | Decided 2026-12-19: people only |
| 3 | When a published change undercuts the binding of a running deployment, what does that deployment do until it is rebound? | Fault rules and shadows keep running, flagged. For each active sequence the publisher must choose to hold it or let it run | Decided 2026-12-19: as recommended |
| 4 | May a site define its own classes? | No. Site tags cover local needs; a new class is proposed to the ontology repository | Decided 2026-12-19: no, site tags only. Replaced on 2026-12-24 by question 6 |
| 5 | What does the node take from open-building-model? | Its ideas and conventions now, no code dependency in the first release | Decided 2026-12-19: ideas and conventions, no code. The library and ontology are the key homes |
| 6 | May a site name its own equipment and point types? | Yes, each as a narrower kind of one released class. Rules, sequences and the binder read only the released class | Decided 2026-12-24: as recommended |
| 7 | When can a site write its own equipment templates? | v0.10.1 Engineer. The packs that carry them stay at v0.17 Integrate | Decided 2026-12-24: as recommended |
| 8 | Must a site tag be declared before it is used? | Yes, once: a name, what it applies to and any fixed values | Decided 2026-12-24: as recommended |

The first five were answered on 2026-12-19, each as recommended. The owner then approved filing the public asks above.

## Amendments after the cross-feature reviews

Made on 2026-12-19, in place in the text above, by owner decision (fold the review corrections into the accepted notes). Source: the data flow review (DF), with the boundary items the command and safety review agreed and the loose ends doc. No owner decision of this note was changed.

1. Model revisions are revisions of the model section in the one site revision stream; records cite the site revision number and the section digest, never a bare “model revision” (DF3; AIO-110).
2. The site time zone lives only in the settings section of the configuration (called the node section before AIO-548), not on the site row (DF5; AIO-201).
3. pt\_ ids are minted at import, before enable; the id register gains the missing kinds; a series is the point id plus its epoch (DF4; AIO-109).
4. Derived points are published points (AIO-194).
5. The binder request digest is an attribute of a binding revision, whose id is a minted bn\_ id (DF2; AIO-203).
6. The model tables live in the one node store SQLite file (loose ends; AIO-79).

### Amendments after the engine team’s review

- **Ontology terms** (owner, 2026-12-19, answering library #298): “We can extend the ontology as far as we need and look to lean into the BRICK verbiage to design what we need where the standard falls short. The ontology project is geared towards that being a central place to store that.” Where Brick has a class, the site model uses it (measured demand, peak demand, load shed, meters). Where it falls short, the ontology extension gains a named class in Brick’s wording, not a generic software signal with a role: schedule-derived inputs (ontology #36) and demand values (ontology #37) are the first cases. Kelva still defines no classes of its own (since 2026-12-24 a site may name types under a released class, “Site types”); it waits for an ontology release and a library pin advance, and binds those inputs by hand meanwhile.
- **Time to next occupied** stays positive while occupied (owner, on AIO-56).

### Amendments after the Open Control status of 19 December

Made on 2026-12-19 from the engine, library and ontology status of 17:45 UTC, checked against Brick 1.5.0 at the ontology’s pin and engine pull request #1265. No owner decision changes.

- **More than one class per entity.** `equipment.class` and `point_meaning.class` become a small class table: entity, class, proposed or accepted, source. An entity may hold more than one accepted class. The binder needs this: it refuses a cooling valve typed only `Chilled_Water_Valve` (`wrong-equipment`), and Brick 1.5.0 makes neither that class nor `Cooling_Valve` a subclass of the other. Publish refuses two accepted classes on one entity that share no ancestor which says what the thing is. Each class counts as its own ancestor. Classes that only gather others do not count: `Class`, `Entity`, `Equipment`, `HVAC_Equipment`, `Electrical_Equipment`, `Point`, `Collection` and RealEstateCore’s `Asset`, `Collection`, `Space` and `Architecture`; the pinned list marks them. The six classes right below `Point` do count. (Design lead, 2026-12-27, AIO-710: before, any ancestor was enough, and since every class of equipment has `Equipment` above it, that refused nothing. A valve that is a fan too would have passed.) The Brick class is still the only stored meaning; there are now one or more of them (AIO-201). Equipment may carry a second class where a rule needs both, as with the cooling valve. A second class is added to a point only when both classes truthfully describe it. Each extra class makes the point a candidate for more inputs, and two candidates for one input are ambiguous, so the review screen shows which inputs a second class adds (agreed with the library side, 18:05 UTC).
- **Templates propose what the binder checks.** A template proposes the most specific class its dictionary row names, an owner (`hasPoint`) for every point, and every class a row needs. A parent class alone, such as `Air_Temperature_Sensor`, gives the binder “not found”; a point with no owner gives `missing-ownership`. Only rows with an explicit `provisional: false` are confirmed; the 14 rows with no flag are treated as provisional (AIO-206).
- **Binder reasons shown.** The applicability table and the coverage report show the binder’s reason for each refused input: not found, `wrong-class`, `missing-ownership`, `wrong-equipment`, or ambiguous until a person proposes one (AIO-204, AIO-208).
- **Bind request contract.** The request is drafted against the `oce/bind/v1` JSON Schema and fixtures in engine pull request #1265. One proposal per input. An input selected by role always carries a `role` constraint and a matching pairing, even when it is the only input. A source is a digest and a path; the request carries no commit. The program revision record keeps the library commit for the node’s own use (AIO-204).
- **Ontology pin.** The node keeps the ontology `core` digest it pins today until the next `core` release, which follows the operations terms for fault case and command claim (AIO-285).

### Amendment after the engine lead’s closing hand-off

Made on 2026-12-20, read against ontology `a5b766d4`. Ontology #34 is done on its development branch: each module publishes a migration record, which the node applies release by release, oldest first, when it moves a site to a new vocabulary pack. The same change adds `dist/open-control.nt`, every module in one file, for readers; the node keeps pinning each module’s own file. Neither is in a release yet. Ontology #35 (missing members in the derivation functions) is still open and ships in a later core release with scheduled occupancy and time to next occupancy (#45); until then the node binds those two inputs by hand.

### Amendment: graph store and SHACL validation

Made on 2026-12-20 by owner decision, from a comparison of RDF stores and SHACL validators read against Oxigraph 0.5.14, Shifty 0.7.0, ontology `7916fa7` and library `31d4abe`. No earlier decision changes.

- **In-memory store** (owner, 2026-12-20). The node builds Oxigraph with its default features off: the in-memory store, with no RocksDB. The graph is rebuilt from the tables at start-up and never backed up, so a disk store would add a C++ build and writes to flash and give nothing back. Each publish loads a new store and swaps readers to it in one step.
- **Shifty validates at publish and on import** (owner, 2026-12-20). The node links [Shifty](https://github.com/gtfierro/shifty) through its crates `shifty-engine` and `shifty-parse`, a SHACL validator and SHACL rule engine built on Oxigraph's crates (BSD-3-Clause, already allowed by `deny.toml`). The crate named plain `shifty` on crates.io is an unrelated project; never add it. It runs off the frame thread, bounded in time and triples like the SPARQL path, and never on a control path.
  - At publish, the generated graph is checked against Brick's shapes and the ontology's checking shapes from the vocabulary pack. A violation is a generator defect: the publish of the tables still goes through, the graph path keeps serving the previous revision and reports itself stale, and the defect is journalled. The binder never reads the graph, so this cannot change a binding.
  - On import, a Brick or 223P model a person brings is validated, and may be run through Brick's SHACL rules to fill in implied classes. The result only ever becomes proposed facts in a draft, with the violations shown at review. The node still runs no reasoner on its own graph.
- **Proposal check, a dry run on request** (design lead, 2026-12-21, [device-onboarding.md](device-onboarding.md)). A person, the `kelva` tool or an agent may ask whether proposed facts would pass, before writing them. The acceptance checks of "Proposed and accepted" decide: they run on every call and a failure means the proposal would be refused at acceptance. Where the graph path is on, the node also builds a trial graph: the neighbourhood of the nodes the proposed facts touch, copied from the latest published revision's generated graph, plus the triples the proposed facts would add; never a draft and never the live graph readers use. It validates that graph against the pack's shapes, and a shape violation is advice that travels with the proposal and is shown at review. Whether Shifty can validate a subgraph by focus node in this way is to be confirmed in its crates before the build; if it cannot, that is an ask upstream, and until then the check validates the whole trial graph within the same bounds. Where the graph path is off (the edge class), the check runs the acceptance checks only and says the shapes are unavailable. One call carries at most 500 proposed facts and is bounded at 2 seconds and 64 MiB, the trial graph's copy included, refused with a typed error past either bound. Each principal runs one check at a time and at most 30 a minute, and the node runs at most two at once; past either, the call is refused with a retry time, and under load the check sheds with the last group as `/mcp` does. The trial graph is dropped when the call returns.
- **Version rule.** Shifty 0.7.0 (`shifty-engine` and `shifty-parse`) pins `oxrdf`, `spareval` and `spargebra` exactly at Oxigraph 0.5.11's versions (Oxigraph 0.5.14 is current). The node's Oxigraph version is the one its Shifty release names, and the two advance together under one issue. A problem in Shifty goes upstream as an ask, not a workaround here (owner, 2026-12-20).
- **Measurement.** The Oxigraph measurement on target hardware (AIO-205) also times Shifty: one validation of a 5,000 point graph against the pack's shapes, and the in-memory store's memory at that size.

## Sources, and what was not checked

Read in code and documents on 2026-12-19; nothing was compiled or run.

- **open-control-ontology** at `69f4feb` (v0.1.0 released at `3fcde55`): the README, `pins/upstream.json`, the extension source and the extension design note. Verified: Brick 1.5.0, QUDT 3.3.0 and RealEstateCore 4.0 inside Brick are the pins; 223P is a reference-only record; the pinned Brick file defines `Loop`, `System`, `hasLocation`, `isMeteredBy`, the RealEstateCore space classes, a BACnet external reference class, and `hasAssociatedTag` on its classes; the extension declares associated tags.
- **open-control-engine** at `a6f44d6f`: the `oce-bind` README, `docs/design/brick-binding.md` and `docs/design/semantic-records.md`. Verified: the binder’s three inputs, its limits, its host lifecycle, the exported index digest, and that the index bytes sit under `tests/`.
- **open-control-library** at `15707e3`: `docs/design/binding-exchange.md`, the point dictionaries and the data package section of `SCHEMA.md`. Verified: the request’s fields and host fact tables; 164 determinate and 203 insufficient decisions over 367 fault input uses; 22 eligible fault plans; 15 dictionary files with 185 point rows, 51 of them `oco:` classes; the data package ships the dictionaries and the extension bytes.
- **open-building-model** at `a2070e3`: the README, the `obm-profile` README and the evidence specification’s headings and identity section.
- **Linear:** AIO-9 with its three comments, and AIO-61.
- Taken from project notes, not re-read: the Oxigraph load measurement; what the driver binding, runtime host, sequence deployment and command authority notes say.

Not checked:

- Oxigraph’s load time, memory and query cost on the target hardware, and its current version and licence.
- Site types beyond a trial with one pump and one sensor (engine `458e78dd`, Brick 1.5.0, 2026-12-24), and how often the nearest-class suggestion is right.
- The size of a real binder request, and the time to fill the applicability table for a whole site.
- How closely Brick’s associated tags match current Project Haystack definitions.
- Which of Brick’s own location classes are retired in 1.5.0 in favour of the RealEstateCore ones.
- Whether `oce-bind`’s request needs a fixed member order; its request types were checked and are private.
- `How the 16 derivation functions split between ones computable from points alone and ones that need commissioned data`.
- The Brick and 223P standards’ own text beyond the pinned files.
- rusty-haystack’s filter parser, as a base for the filter language.

Related notes: [driver binding](driver-binding.md), [sequence deployment](sequence-deployment.md), [runtime host](runtime-host.md), [command authority](command-authority.md), platform outline, ideas from archived work.

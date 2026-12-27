# Design note: a field device from discovery to running (AIO-871)

Status: written by the design lead on 2026-12-21 from the device onboarding design pass. The owner
answered its three questions on 2026-12-21, all as recommended. Design only; nothing here is built or
tested.

This note ties the steps other notes already settle into one path a person walks with one field
device, BACnet first, from an empty network to a device that is supervised and running. It adds
little of its own: a computed onboarding strip on the device page, a guided flow for small jobs, a
thin classification step in v0.5.1 Faults, and the agent's tools for tagging. Everything else is
settled where the tables below point, and those notes win where this one summarises them.

## Summary

- **One path, thirteen stages, no new state machine.** Each stage ends in a record the node already
  keeps. Where a device stands is computed from those records, as the readiness board computes it
  for equipment ([engineering-commissioning.md](engineering-commissioning.md)).
- **History is not a step.** Every enabled point is collected and recorded from the publish that
  enables it, with a policy from its class ([histories.md](histories.md), "Collection"). A person only tunes a policy
  where the default is wrong.
- **Commissioning a device is three things**: point checkout (test write and physical effect, and
  sensors against an instrument), the device actions of command authority (time sync, reinitialize,
  the node's alarm recipient entry and the rest, each off by default per network or device), and
  from v0.7 Diagnose Toolbox write mode
  ([remote-administration.md](remote-administration.md)). Every one that writes is an audited
  command authority act; the node writes no control program of its own into a controller.
- **Rules first, agents second, people accept.** Device profiles and naming rules propose classes
  with AI off from v0.5.1. With AI on, an agent's main output is naming rules and profiles drafted from
  a few examples a person labels, which then run with AI off.

## The stages

Stages 0 to 5 send no writes to a device. From stage 6 a person's device actions and Toolbox write mode
acts may write, each through command authority and none before v0.7, and automation commands a point
only after its checkout at stage 8. Stages overlap in time on a real job, and every device re-enters stage 12 for its life.

| Stage | What the person does | Record it leaves | Who may | Milestone | Settled in |
| --- | --- | --- | --- | --- | --- |
| 0. Network | On the box, in the node settings file: interface and local port, which the page shows read-only. On the row: network number, timing, foreign device registration, request budget | `network` row | Engineer; the node settings file, whoever administers the box | Node file v0.3; network settings on Drivers v0.7 Diagnose (AIO-311) | [driver-binding.md](driver-binding.md) |
| 1. Discover | A scoped scan, paced by the request budget, schedulable, stoppable | A discovery record per device: complete, or not read with no rows offered. The scan on the box at v0.3 prints and keeps no record | A person with Capture (Technician and up); an agent proposes a plan | On the box v0.3 (“Before the pages”); API and page v0.5.1 | [driver-binding.md](driver-binding.md) |
| 2. Accept the device | Review beside known devices, instance conflicts, device profile match | `device` row, device facts, in a `drivers` draft | Edit drafts and Publish (Engineer and up); an agent with the Publish right | Node file v0.3; API and page v0.5.1 | [driver-binding.md](driver-binding.md) |
| 3. Enable points | Select by profile, filter or one by one; settings in layers; enable | The enabled flag and the settings on `point` rows, whose ids were minted at import, in the same draft | As stage 2 | Node file v0.3; API and page v0.5.1 | [driver-binding.md](driver-binding.md), [histories.md](histories.md) |
| 4. Describe | Accept proposed classes, owners and relations; make equipment; place it | Proposed and accepted facts in a draft | Engineer accepts; agents propose | Profile and naming-rule proposals and review by equipment v0.5.1; templates and bulk accept v0.7.1 | [site-model.md](site-model.md) |
| 5. Publish | Read the plan and its impact; publish. A small draft may be published right after stage 3 | Site revision. Collection and history of the points it enables start here | Engineer | v0.5.1 | [site-model.md](site-model.md) |
| 6. Watch | Fault rules bind, trial and go live; alarms; controller alarms mirrored, faster where a person adds the node's alarm recipient entry | Binding revisions, deployments, alarm rules; the recipient entry's device action record | Engineer; the recipient entry needs its own device-action right; agents propose rules only | Alarms v0.5, fault rules v0.5.1; the recipient entry v0.7 Diagnose; binding by hand on screen v0.7.1 | [fault-detection.md](fault-detection.md), [alarms-events.md](alarms-events.md) |
| 7. Prepare commands | Allow list, fallback or safe-to-hold, slot survey, level table | Allow list, survey, confirmed table | Engineer, Administrator | v0.6, with the allow list editor, slot survey and level table screens | [command-authority.md](command-authority.md) |
| 8. Check out | Test write with read-back and physical effect, and each sensor checked against an instrument, from a phone | Checkout record | Technician and up; never agents | v0.7.1 | [engineering-commissioning.md](engineering-commissioning.md) |
| 9. Programs | Sequences in shadow, promoted by a named person | Program and binding revisions | Engineer | v0.10 | [sequence-deployment.md](sequence-deployment.md) |
| 10. Test | Functional test scripts per unit | Test runs | Technician and up | v0.10 | [engineering-commissioning.md](engineering-commissioning.md) |
| 11. Hand over | Package; the site's Administrator or Owner accepts | Package with digest | A person with Accept handover, never an outside party | v0.12 | [engineering-commissioning.md](engineering-commissioning.md) |
| 12. Run and change | Rescan differences, replaced devices, device actions (the node's alarm recipient entry among them), the toolbox | Differences, confirmations, audited acts | Engineer; each device action needs its own right | v0.7 Diagnose, toolbox and device actions | [driver-binding.md](driver-binding.md), [troubleshooting-toolbox.md](troubleshooting-toolbox.md) |

## The onboarding strip

The device page carries a row of computed steps: Discovered, Accepted, Points enabled (n of m
offered), Described (n of the enabled points with an accepted class and owner), Published, In use (n
bound to a rule or an alarm), and from v0.7.1 Allow-listed and Checked out. Each step is done, in
progress with a count, or blocked with a link to the record that blocks it. It stores nothing. It
arrives with the device page in v0.5.1 Faults.

The readiness board cannot do this job, and its Programs column covers both stage 6's fault rules and stage 9: it has one row per piece of equipment, and until stage 4 a
device's points are on no equipment.

## Screens on the path

The Drivers pages (each network's discover, review and enable, owner 2026-12-21) follow [operator-workspace.md](operator-workspace.md) and the
rest follow [engineering-commissioning.md](engineering-commissioning.md). This note adds four rules
to them:

1. The scan page says that it sends no writes, and shows the request budget it will use, the time it
   expects to take and a stop control. A stopped scan keeps the complete records it has; the device
   being read when it stopped gets a record in the state "not read" that offers no rows
   ([driver-binding.md](driver-binding.md), `discovery_record`).
2. A device profile match is shown as a count ("28 of 30 match; 2 differ"), and the exceptions open
   one at a time.
3. With no profile, point selection preselects nothing, filters by object type, and hides device,
   program, file and notification class objects by default. The enable summary shows the poll load
   against the network budget, the expected history growth per day and each point's recording
   policy, and says that collection and history start when the draft is published.
4. Until network settings become editable in v0.7 Diagnose, each network's page under Drivers shows them
   read-only with where each one is set. A point with no accepted owner has no generated page: it
   shows on its device page and on Unplaced, a page of Drivers beside the list of drivers
   that lists every enabled point on the site with no accepted owner, until it is described. A point
   with an accepted class must have an accepted owner or it blocks a publish; a point with neither
   never blocks ([site-model.md](site-model.md), "Drafts and revisions").

### Rights on the path

A scan is a survey, so it needs the Capture right: a Technician may scan. Accepting a device and
enabling points change what the node reads, so they are drafted changes of the `drivers` section that
take effect at their publish and need Edit drafts and Publish: a Technician may scan and not enable
([settings-and-rights.md](settings-and-rights.md), “The rights register”; design lead, 2026-12-22,
AIO-897, AIO-898).

### Before the pages

The operations and pages for scan, review, enable and publish arrive at v0.5.1 Faults. From v0.3 Collect
to v0.4 Serve the node file stays the one author of networks, devices, enabled points and bindings made
by hand (design lead, 2026-12-22). Devices, points and bindings leave it at v0.5.1; the network's row
stays in it until v0.7 Diagnose ([configuration-identity.md](configuration-identity.md)). At each start
the node compares the file with the head site revision and publishes a difference as a new revision
whose author is the node's own service named "node file", with the file's digest in the record
([configuration-identity.md](configuration-identity.md), “The node settings file is kept small”).
Whoever administers the box is the person behind it. Only the tables the file still holds are compared.
From v0.5.1 a file that still has devices, points, bindings or the rule is refused with the reason,
already at the first start of that release, while the person who updated is there. No point that was ever
enabled is lost: the start before had published it, with its id. The refusal says how many entries have an
id that the store does not have. A scan at v0.5.1 finds their objects again under new ids. Whoever wants to
keep such an id enables the entry and starts the node once more before the update; the guide's page on the
update says so.

To make that usable for more than a few points, `kelva-node` gains a scan command at v0.3 Collect. It
runs on the box while the node is stopped, scans one network of the file within its request budget,
sends no writes, and prints the devices and points it found as JSON in the form of the node file, for
a person to review and take over. It never edits the file. An agent has no road to it.

- **Scope.** The person names the scope: an instance range or network numbers. There is no default
  scope. Without one the command says what to give and sends nothing. Everything is scanned only when
  asked for by that name, with a warning that it reaches every device. Before the first request it
  prints how many requests and how long it expects.
- **Only devices and points.** The output is one JSON object with the lists `devices` and `points`, as
  the node file has them, and a third list, `remarks`, which the node file does not take. It never
  holds a network, a binding, an allow list entry or a level. What the scan saw can never make a point
  commandable.
- **Taking a point is enabling it.** A device's entry is ready to use. Every point has
  `"enabled": false`, and a person removes that, or says `true`, for the ones they want. A point without
  the key is enabled. So a scan can be taken over whole, by hand or with a tool such as `jq`. Device,
  program, file and notification class objects are left out unless asked for.
- **What a scan cannot know is marked.** Stale-after gets the driver's default for the poll class. A range
  is proposed only where the device gives one. The scan puts each value through the file's own check of
  its form, and one that the check would refuse counts as not given: a name without a letter or a digit,
  or a range whose limits are not finite, beyond ±9,007,199,254,740,991, equal or the wrong way round. A field the file requires and the
  device did not give is left out and named in the `note` of its entry, never guessed. `--check` refuses
  the entry for it once the point is enabled.
- **Ids stay.** Each entry carries a fresh id. The id counts from the moment a person takes it over: a
  later scan with that file recognises the device by its instance and the point by its object, prints neither
  again, and says in `remarks` what changed about them.
- **Incomplete is said.** A device that was not read to the end is named in `remarks` with the reason,
  with no entry and no points.
- **What a remark is.** One object with a `code` in snake_case, a `text` that the node wrote, and the
  `device` instance and the `object` where it is about one. What a device said stands in fields of its
  own (`vendor`, `model`, `description`, `state_texts`, `was`, `now`), never inside `text`.
- **Every text from a device is cleaned, then escaped.** Each is cleaned as every text from the field is:
  at most 256 bytes, with U+FFFD in place of a character that is not safe to show. A text that was cut has
  a remark. Then the JSON writer writes it as one string, never put together by hand. So no text from the
  field can become a key or an entry of the file that also holds the allow list, and no value from a device
  makes the file refuse a scan that was taken over whole.
- **The file's limits hold.** The file is bounded in bytes and in entries, and entries that are not
  enabled and notes count towards them. `remarks` begins with how many points were found and how much
  room the given file has. A site that does not fit is not cut short: everything is printed, and a
  person takes over what they want.
- **Refused while the node runs.** It does not start while the node holds the store or the port.

**A point that is not enabled in the node file** (design lead, 2026-12-23). What `"enabled": false` does
depends on whether the site already has the point:

| The entry | The head revision has the point | It does not |
| --- | --- | --- |
| Enabled | It is collected | It is published and collected |
| `"enabled": false` | It is published with the flag off: the point is disabled and keeps its row, its id and its history, and `true` brings it back | It is left out: nothing of it is collected or published |
| Taken out of the file | The point is retired; its id and history stay | Nothing changes |

- **What is always checked,** enabled or not: the form of every field that is there, that its id and its
  object on that device are there once, and that its device is in the file.
- **What may be missing.** An entry that is left out may lack any other field. For a point that the head
  has, the start asks for every field, as for an enabled one, and names what is missing. `--check` says it
  too when it can read the store, which it can only while the node is stopped. When it cannot, it names
  every entry that is off and lacks a field, and says that it did not look.
- **Nothing may use it.** A rule input or an allow list entry that names a point which is not enabled is
  refused, and the finding says that this is the reason. An allow list entry is taken out in the same
  edit. The file always has its one rule, so a point that the rule reads can be switched off only when
  that input gets another point, or the file names another rule. `--check` says so before the node is
  stopped.
- **What the node still holds there.** The stop before the restart releases it. After a crash the next start
  takes such a claim up, and it ends with its lease or by a person's release; from v0.4 the start itself
  releases it (AIO-1317; [driver-binding.md](driver-binding.md), “How a changed set of points is taken live”).
- **An entry that is put back** with the id that it had is the same point again: it leaves retirement with
  its history, which shows the gap. With `"enabled": false` it is left out like any point that the head does
  not have, so the point stays retired until it is enabled. An id that belonged to one point is never given
  to another; a different point gets a new id.
- **When it comes.** The key `enabled` (AIO-1321) arrives before the scan command (AIO-1030), after the point tables that
  hold the flag (AIO-706). Until then the file does not know the key.

### The guided flow

Decided (owner, 2026-12-21, question 3): from v0.7.1 Commission, Drivers offers "Add a device", one page
that walks one device or one profile batch through stages 1 to 6 in order: scope, accept, enable,
describe with the profile or template proposals, publish a small draft, which is when its points
start to be collected, and bind the rules that now apply. Every step writes the same records as the tab pages and the flow stores no state of its own,
so a person can leave at any step and finish in the tabs. It is for small jobs, such as adding a few
controllers to a running site; a first import of hundreds of devices stays on the tab pages.

## Classification in v0.5.1 Faults

Decided (owner, 2026-12-21, question 1): a person can classify points in v0.5.1 Faults. Two pieces move
there: a proposer that turns device profiles and naming rules into proposed facts, each with its
reason in words, and a classification review by equipment that accepts or rejects proposed facts one
at a time into a draft. The review lives on the Model page, which arrives at v0.5.1 with the review
and naming rules as checked text ([operator-workspace.md](operator-workspace.md)). Template apply, bulk accept by template and
the exception list stay in v0.7.1 Commission. Before this, nothing proposed a class until then, and the
v0.5.1 closing test (AIO-490), which walks a scan, review and enable, and a fault family raising a
case, through the API and workspace, held only on a
seeded site model.

At v0.5.1 a naming rule enters a site as schema-checked text on the Model page, or through the API
operation behind it, into a draft; it is kept in the site configuration's `model` section with the
templates in use ([configuration-identity.md](configuration-identity.md)). `kelva site apply` carries
it from v0.7.1, and file packs carry rules to the next site from v0.17. A device profile enters the same way, on the
Drivers pages and into a `drivers` draft ([driver-binding.md](driver-binding.md), "Device profiles").

## Point tagging with AI off and AI on

Both paths end in proposed facts that pass the acceptance checks of [site-model.md](site-model.md)
and that only a person accepts (owner, 2026-12-19). What differs is how fast the proposals come and
how much the person reviews.

Evidence behind the design: guessing the class of each point from its name is weak (26.6 to 35.6%
on 7,429 BACnet point names in eight buildings, PNNL-38511), while learning a site's naming pattern
from expert examples is strong (99% from 100 to 160 examples in buildings with thousands of points,
Scrabble, BuildSys 2018, which trained a model on the examples rather than drafting rules). Giving a
model a site's labelled examples and asking it for a short list of classes, with disagreements sent to
a person, also helped in a two-building study (Brick-DICL, 2026). Kelva's AI-on path drafts rules a
person can read instead of training a model; how many examples that needs is not known, and the "10
to 20" below is a design guess the bench measurement tests.

| Step | AI off | AI on |
| --- | --- | --- |
| Narrowing | Kind, unit and direction rule classes out | Same, done by the node before an agent sees the point |
| Known controllers | A device profile proposes each point's class | The agent finds a matching profile, or drafts one from one device for a person to save |
| Site naming | A person writes naming rules as checked text | The person labels example points (10 to 20 is a guess the bench tests); the agent drafts naming rules that explain them and shows what each would cover |
| Equipment | A person applies a template from the library's point dictionaries | The agent ranks templates by fit and proposes which points fill each slot |
| Leftovers | A person classifies them one by one | The agent proposes a class for each, with its reason and the shortlist it chose from |
| Relations | Naming rules where names carry feeds; otherwise drawn or imported | The agent proposes feeds and populations from names, descriptions and schedules the person supplies |
| Acceptance | People, one by one or in bulk by template | The same; agents never accept |

### The agent's tools

An agent works through the API only, with the vocabulary pack (Brick and the named extension classes
of open-control-ontology at the pinned version) and the library's point dictionaries as its ground
truth. Five operations serve it, each also open to people and the `kelva` tool, and each a tool in
the catalog ([api-agent-interface.md](api-agent-interface.md), "First tool set"):

1. **Vocabulary lookup** (`kelva_vocabulary`, level 1). Search classes by words; read a class's ancestors, quantity, kind and
   expected unit, from the pinned pack only.
2. **Proposal check** (`kelva_check_proposal`, level 1). The acceptance checks and the pack's shapes
   run on proposed facts as a dry run on a trial graph, before they are written, bounded in size,
   time, memory and rate ([site-model.md](site-model.md), "Amendment: graph store and SHACL
   validation").
3. **Rule trial** (`kelva_try_rule`, level 1). A draft naming rule or profile runs over the site's points and returns what it
   would propose, what it would miss and where it would clash with an accepted fact.
4. **Template fit** (`kelva_fit_template`, level 1). For a device or a group of points, the library templates ranked by filled
   slots, with missing and extra points.
5. **Write a draft** (`kelva_draft_model`, level 4). Proposed facts, or a draft naming rule or
   profile, written into a draft under the agent's own identity, sized as a work package. It may also
   propose a site type, with a reason that names the nearest released classes and says why each does
   not fit ([site-model.md](site-model.md), "Site types").

Rule trial and template fit return point and device names read from the field, so those names come in
the untrusted text envelope. The operations behind tools 1 to 4 arrive with the Model page in v0.5.1
Faults, for people in the workspace and the `kelva` tool with AI off; the MCP tools and the prompt
arrive at v0.11 Agents, the agents' door to the same operations. The
Commissioning mapper role, after the first release, has a ceiling of level 2: under it the agent uses
the four reads and hands its proposals to the person, who writes them into a draft; only an agent
granted level 4 writes drafts itself.

The MCP prompt `onboard_device` strings them together, beside the toolbox's `investigate_point`. The
output that matters most is the naming rules and profiles a person saves: they keep working with AI
off and carry to the next site in a file pack, and a single profile as one file from v0.11.1 (AIO-864).

The agent's limits on the whole path: it proposes a scan plan, sent as a proposal (`kelva_propose`) that a person allowed to
start that scan approves in the workspace (surveys need a person, [troubleshooting-toolbox.md](troubleshooting-toolbox.md), question 2). At level 4 with the
Publish right it may accept a device and enable points itself, in a draft it wrote (owner, 2026-12-21, AIO-894;
[agent-tools.md](agent-tools.md), "Publishing"); without the right it proposes them. It never accepts a fact, makes a rule live, edits the allow list, makes a test write
or records an observation.

### Measuring it

The bench onboarding measurement (AIO-530, [simulation-bench.md](simulation-bench.md)) reports, on
the gate plant: coverage (the share of points with a proposal), accuracy (proposals that match the
plant's ground truth) and review actions left per thousand points, with relations proposed against
needed. It runs with AI off; from v0.11 a later issue adds an AI-on run with points covered per
labelled example. The gate plant is small, so the figures say nothing about a site of thousands of
points, and no person is timed.

## Owner questions

| # | Question | Recommendation | Answer |
| --- | --- | --- | --- |
| 1 | Classify points before Commission, or wait for it? | Before it, with the first review pages (now v0.5.1 Faults): profile and naming-rule proposer, review by equipment; templates and bulk accept in Commission (now v0.7.1) | Decided as recommended (owner, 2026-12-21) |
| 2 | May engineering mode (now Toolbox write mode) add the node to a controller's alarm recipient list? | Yes, one guided act per device from v0.7 Diagnose, refused at a BMS site unless enabled per device | Decided as recommended (owner, 2026-12-21). Confirmed by the owner the same day as a device action like the others: its own right, off until an Administrator enables it per network or device at every site, and per device only at a site with a BMS |
| 3 | A guided "Add a device" flow for small jobs? | Yes, at v0.7.1, writing the same records as the tab pages | Decided as recommended (owner, 2026-12-21) |

## Sources

- M. Jain, R. G. Lutes and S. Katipamula, "Automated Tagging and Semantic Mapping of BACnet Metadata
  to Brick Schema for Building Automation Systems", PNNL-38511, Pacific Northwest National
  Laboratory:
  <https://www.pnnl.gov/publications/automated-tagging-and-semantic-mapping-bacnet-metadata-brick-schema-building>
- Koh et al., "Scrabble: transferrable semi-automated semantic metadata normalization using
  intermediate representation", BuildSys 2018: <https://jbkoh.github.io/publication/scrabble_paper>
- Y. Qian et al., "Brick-DICL: Dynamic In-Context Learning for Automated Brick Schema
  Classification", arXiv 2606.17637, 2026 (retrieval of labelled examples and a three-class shortlist,
  with disagreements sent to a person; two buildings): <https://arxiv.org/abs/2606.17637>

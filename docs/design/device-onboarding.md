# Design note: a field device from discovery to running (AIO-871)

Status: written by the design lead on 2026-12-21 from the device onboarding design pass. The owner
answered its three questions on 2026-12-21, all as recommended. Design only; nothing here is built or
tested.

This note ties the steps other notes already settle into one path a person walks with one field
device, BACnet first, from an empty network to a device that is supervised and running. It adds
little of its own: a computed onboarding strip on the device page, a guided flow for small jobs, a
thin classification step in v0.5 Watch, and the agent's tools for tagging. Everything else is
settled where the tables below point, and those notes win where this one summarises them.

## Summary

- **One path, thirteen stages, no new state machine.** Each stage ends in a record the node already
  keeps. Where a device stands is computed from those records, as the readiness board computes it
  for equipment ([engineering-commissioning.md](engineering-commissioning.md)).
- **History is not a step.** Every enabled point is recorded from the moment it is enabled, with a
  policy from its class ([histories.md](histories.md), "Collection"). A person only tunes a policy
  where the default is wrong.
- **Commissioning a device is three things**: point checkout (test write and physical effect), the
  device actions of command authority (time sync, reinitialize, off by default per device), and from
  v0.7 the toolbox's engineering mode ([remote-administration.md](remote-administration.md)). The
  node never programs a field controller.
- **Rules first, agents second, people accept.** Device profiles and naming rules propose classes
  with AI off from v0.5. With AI on, an agent's main output is naming rules and profiles drafted from
  a few examples a person labels, which then run with AI off.

## The stages

Nothing before stage 7 writes to a device, and automation commands a point only after its checkout at
stage 8. Stages overlap in time on a real job, and every device re-enters stage 12 for its life.

| Stage | What the person does | Record it leaves | Who may | Milestone | Settled in |
| --- | --- | --- | --- | --- | --- |
| 0. Network | Interface, port, network number, foreign device registration, request budget | `network` row | Engineer | Node file v0.3; networks page v0.7 | [driver-binding.md](driver-binding.md) |
| 1. Discover | A scoped scan, paced by the request budget, schedulable, stoppable | A discovery record per device, complete or absent | People; an agent proposes a plan | API v0.3; page v0.5 | [driver-binding.md](driver-binding.md) |
| 2. Accept the device | Review beside known devices, instance conflicts, device profile match | `device` row, device facts | People only | v0.3; page v0.5 | [driver-binding.md](driver-binding.md) |
| 3. Enable points | Select by profile, filter or one by one; settings in layers; enable | `point` rows with stable ids; history starts | People only | v0.3; page v0.5 | [driver-binding.md](driver-binding.md), [histories.md](histories.md) |
| 4. Describe | Accept proposed classes, owners and relations; make equipment; place it | Proposed and accepted facts in a draft | Engineer accepts; agents propose | Profile and naming-rule proposals and review by equipment v0.5; templates and bulk accept v0.7 | [site-model.md](site-model.md) |
| 5. Publish | Read the plan and its impact; publish | Site revision | Engineer | v0.5 | [site-model.md](site-model.md) |
| 6. Watch | Fault rules bind, trial and go live; alarms; controller alarms mirrored | Binding revisions, deployments, alarm rules | Engineer; agents propose | v0.5; binding by hand on screen v0.7 | [fault-detection.md](fault-detection.md), [alarms-events.md](alarms-events.md) |
| 7. Prepare commands | Allow list, fallback or safe-to-hold, slot survey, level table | Allow list, survey, confirmed table | Engineer, Administrator | v0.6 | [command-authority.md](command-authority.md) |
| 8. Check out | Test write with read-back and physical effect, from a phone | Checkout record | Technician and up; never agents | v0.7 | [engineering-commissioning.md](engineering-commissioning.md) |
| 9. Programs | Sequences in shadow, promoted by a named person | Program and binding revisions | Engineer | v0.10 | [sequence-deployment.md](sequence-deployment.md) |
| 10. Test | Functional test scripts per unit | Test runs | Technician and up | v0.10 | [engineering-commissioning.md](engineering-commissioning.md) |
| 11. Hand over | Package; the owner's administrator accepts | Package with digest | Owner's administrator | v0.12 | [engineering-commissioning.md](engineering-commissioning.md) |
| 12. Run and change | Rescan differences, replaced devices, device actions, the toolbox | Differences, confirmations, audited acts | Engineer, Technician | v0.7 toolbox | [driver-binding.md](driver-binding.md), [troubleshooting-toolbox.md](troubleshooting-toolbox.md) |

## The onboarding strip

The device page carries a row of computed steps: Discovered, Accepted, Points enabled (n of m
offered), Described (n of the enabled points with an accepted class and owner), Published, In use (n
bound to a rule or an alarm), and from v0.7 Allow-listed and Checked out. Each step is done, in
progress with a count, or blocked with a link to the record that blocks it. It stores nothing. It
arrives with the device page in v0.5 Watch.

The readiness board cannot do this job: it has one row per piece of equipment, and until stage 4 a
device's points are on no equipment.

## Screens on the path

The Drivers pages (each network's discover, review and enable, owner 2026-12-21) follow [operator-workspace.md](operator-workspace.md) and the
rest follow [engineering-commissioning.md](engineering-commissioning.md). This note adds four rules
to them:

1. The scan page says that it sends only reads, and shows the request budget it will use, the time it
   expects to take and a stop control. A stopped scan keeps the complete records it has; the device
   being read when it stopped gets none and is listed as not read.
2. A device profile match is shown as a count ("28 of 30 match; 2 differ"), and the exceptions open
   one at a time.
3. With no profile, point selection preselects nothing, filters by object type, and hides device,
   program, file and notification class objects by default. The enable summary shows the poll load
   against the network budget, the expected history growth per day and each point's recording
   policy, and says that history starts now.
4. Until network settings become editable in v0.7, each network's page under Drivers shows them
   read-only with where each one is set. A point with no accepted owner has no generated page: it shows on its device page and in an
   Unplaced list under Drivers until it is described.

### The guided flow

Decided (owner, 2026-12-21, question 3): from v0.7 Commission, Drivers offers "Add a device", one page
that walks one device or one profile batch through stages 1 to 6 in order: scope, accept, enable,
describe with the profile or template proposals, publish a small draft, and bind the rules that now
apply. Every step writes the same records as the tab pages and the flow stores no state of its own,
so a person can leave at any step and finish in the tabs. It is for small jobs, such as adding a few
controllers to a running site; a first import of hundreds of devices stays on the tab pages.

## Classification in v0.5 Watch

Decided (owner, 2026-12-21, question 1): a person can classify points in v0.5 Watch. Two pieces move
there: a proposer that turns device profiles and naming rules into proposed facts, each with its
reason in words, and a classification review by equipment that accepts or rejects proposed facts one
at a time into a draft. Template apply, bulk accept by template and the exception list stay in v0.7
Commission. Before this, nothing proposed a class until v0.7, and v0.5's promise of a fault case from
a scan held only on a seeded site model.

## Point tagging with AI off and AI on

Both paths end in proposed facts that pass the acceptance checks of [site-model.md](site-model.md)
and that only a person accepts (owner, 2026-12-19). What differs is how fast the proposals come and
how much the person reviews.

Evidence behind the design: guessing the class of each point from its name is weak (26.6 to 35.6%
on 7,429 BACnet point names in eight buildings, PNNL, 2026), while learning a site's naming pattern
from expert examples is strong (99% from 100 to 160 examples in buildings with thousands of points,
Scrabble, BuildSys 2018). A site's names follow few patterns, so one learned rule covers hundreds of
points.

| Step | AI off | AI on |
| --- | --- | --- |
| Narrowing | Kind, unit and direction rule classes out | Same, done by the node before an agent sees the point |
| Known controllers | A device profile proposes each point's class | The agent finds a matching profile, or drafts one from one device for a person to save |
| Site naming | A person writes naming rules as checked text | The person labels 10 to 20 example points; the agent drafts naming rules that explain them and shows what each would cover |
| Equipment | A person applies a template from the library's point dictionaries | The agent ranks templates by fit and proposes which points fill each slot |
| Leftovers | A person classifies them one by one | The agent proposes a class for each, with its reason and the shortlist it chose from |
| Relations | Naming rules where names carry feeds; otherwise drawn or imported | The agent proposes feeds and populations from names, descriptions and schedules the person supplies |
| Acceptance | People, one by one or in bulk by template | The same; agents never accept |

### The agent's tools

An agent works through the API only, with the vocabulary pack (Brick and the named extension classes
of open-control-ontology at the pinned version) and the library's point dictionaries as its ground
truth. Five operations serve it, each also open to people and the `kelva` tool:

1. **Vocabulary lookup.** Search classes by words; read a class's ancestors, quantity, kind and
   expected unit, from the pinned pack only.
2. **Proposal check.** The acceptance checks and the SHACL shapes run on a proposed fact as a dry
   run, before it is written.
3. **Rule trial.** A draft naming rule or profile runs over the site's points and returns what it
   would propose, what it would miss and where it would clash with an accepted fact.
4. **Template fit.** For a device or a group of points, the library templates ranked by filled
   slots, with missing and extra points.
5. **Write a draft.** Proposed facts, or a draft naming rule or profile, written into a draft under
   the agent's own identity, sized as a work package.

The MCP prompt `onboard_device` strings them together, beside the toolbox's `investigate_point`. The
output that matters most is the naming rules and profiles a person saves: they keep working with AI
off and carry to the next site in a file pack.

The agent's limits on the whole path: it proposes a scan plan and a person approves it (surveys need
a person, [troubleshooting-toolbox.md](troubleshooting-toolbox.md), question 2); it never accepts a
device, enables a point, accepts a fact, makes a rule live, edits the allow list, makes a test write
or records an observation.

### Measuring it

The bench onboarding measurement reports, for both paths on the same bench building: the share of
points proposed, the share of proposals accepted unchanged, and person-minutes per 100 points; and
for AI on, points covered per example the person labelled.

## Owner questions

| # | Question | Recommendation | Answer |
| --- | --- | --- | --- |
| 1 | Classify points in v0.5 Watch, or wait for v0.7? | v0.5: profile and naming-rule proposer, review by equipment; templates and bulk accept in v0.7 | Decided as recommended (owner, 2026-12-21) |
| 2 | May engineering mode add the node to a controller's alarm recipient list? | Yes, one guided act per device from v0.7, refused at a BMS site unless enabled per device | Decided as recommended (owner, 2026-12-21) |
| 3 | A guided "Add a device" flow for small jobs? | Yes, at v0.7, writing the same records as the tab pages | Decided as recommended (owner, 2026-12-21) |

## Sources

- PNNL, "Automated tagging and semantic mapping of BACnet metadata to the Brick schema", 2026:
  <https://www.pnnl.gov/publications/automated-tagging-and-semantic-mapping-bacnet-metadata-brick-schema-building>
- Koh et al., "Scrabble: transferrable semi-automated semantic metadata normalization using
  intermediate representation", BuildSys 2018: <https://jbkoh.github.io/publication/scrabble_paper>
- Brick-DICL, arXiv 2606.17637, 2026 (retrieval of labelled examples and a three-class shortlist,
  with disagreements sent to a person; two buildings): <https://arxiv.org/abs/2606.17637>

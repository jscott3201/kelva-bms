# Kelva fault detection service design note (AIO-16)

Exported on 2026-12-19 from the accepted note. This file is now the source: amend it by pull request. Diagrams were not exported; a line in italics marks where each one stands in the original.

Status: accepted by the owner on 2026-12-19, with all seven owner questions decided. Design only: nothing here is built or measured, and the one run it cites, a bench prototype for the first gate set, is recorded on AIO 77. Library read at `15707e3` (engine pin `2fc24871`, engine 0.12.0); engine read at `a6f44d6f` (development, 0.13.0). Amended on 2026-12-19 with the corrections of the cross-feature reviews and the site rule amendment (AIO-178); the section “Amendments after the cross-feature reviews” lists each change and its source. Amended on 2026-12-20 by the priority array pass (AIO-780: an outside value on a virtual array counts as an override for AHU-0027) and on 2026-12-21 after its cross-note pass (a field schedule’s slot never counts; AIO-818).

**Amended on 2026-12-21 (owner, analytics provider review).** A person can issue a findings report on chosen cases from v0.8.1 (AIO-924, “The findings report”), start a chosen set of rules in trial with one step (AIO-949, “Enabling in bulk”), and carry a site’s rule choices and tuned values to another site in a file pack from v0.17 (AIO-951, [engineering-commissioning.md](engineering-commissioning.md), “Fault rule choices in a pack”).

## Recommendation in brief

The fault service is the crate `kelva-faults`. It turns the library’s 137 fault rules into findings a person can act on, and it adds no rule logic of its own. The recommendation has seven parts.

1. **A rule is deployed per piece of equipment, like a sequence that cannot write.** The service takes rules from the library’s data package at the pinned commit, asks the binder which equipment each rule fits, and keeps a coverage report that says why every other pairing cannot run.
2. **Every frame gets one of three answers: fault, clear or not evaluated.** Not evaluated is a first-class result with a reason. It is never shown as healthy. The library says this on every card, and the host is the only place it can be enforced.
3. **The card’s gate becomes a recorded gate.** All 137 cards state a precondition in prose that the host must enforce. A rule goes live only with a gate a person recorded for it, or a named waiver.
4. **A rule earns the right to open cases.** It runs over recorded history, then silently on live data, and a named person makes it live after reading the trial report.
5. **A case carries a fault from finding to proof of repair.** One case per rule and equipment, or per point for a rule that runs per point, with frozen evidence, the playbook, a work item and a re-test receipt produced by the same rule.
6. **Grouping uses only what the library declares**: clusters, suppression lists and sensor adjudication. The service infers no causes in the first release.
7. **Impact figures are honest about their basis.** A kilowatt or cost figure appears only where it is computed from measured points. Otherwise the case shows the card’s published range, labelled as a population estimate.

The design asks four things of the library and none that are new of the engine. It also found two mismatches with accepted work, listed under “Running a rule”: 48 rules are verified at a clock the runtime host does not offer, and the Kelva repository pins a newer engine than the one the library is verified on.

## What exists today

The library ships rules and their evidence. Everything that happens after a rule’s output goes true is unbuilt. These facts were read in the repositories on 2026-12-19; the counts were made by script over the card front matter, the vector files and the rule graphs.

| Subject | What the library or engine holds | What it means for the service |
| --- | --- | --- |
| Rules | 137 fault bundles in 14 equipment families, all `verified`: 113 rule based, 23 statistical, 1 meta | The catalogue. The service authors none; site-written rules enter as described under “Site-written fault rules”. |
| What verified means | The graph does what its vectors say on engine 0.12.0, and every listed mutant is caught. The contract says it is not field evidence and does not cover the host | The user interface must not let “verified” read as “proven on buildings” |
| Host duties named by the contract | Data quality, operating-state gating, suppression, unit conversion and point binding are “the host’s, declared on the card and enforced by no tool” | These are this note’s subject |
| Preconditions | Every one of the 137 cards has a `preconditions` field in prose. Unmet means the verdict is NO\_EVAL, “not healthy” | No machine-readable gate exists. The largest gap found |
| Outputs | 53 rules have only `yFault`. The other 84 add outputs such as `yWindowValid`, `yLoadOk` or `yFailToStart` | Some outputs are evaluation gates and some are sub-verdicts. The card says which only in prose |
| Clock | Each rule is verified at one tick: 60 s for 79 rules, 300 s for 46, and 5, 10, 30, 150 or 180 s for the remaining 12 | A rule runs at its verified tick |
| Clock condition | 8 rules with sampled counters need a frame at every sample instant, and read NO\_EVAL for a stated time after a skipped one or a restart | Frame times must be nominal: start plus k times period |
| Binding | 30 rules have every input confirmed (ahu 7, hw 5, vav 5, pmp 4, chw 2, fpb 2, tower 2, erv 1, fcu 1, rtu 1). 22 have an eligible binder plan. Both counts are at library `15707e3`; the later commit `37b6f1f4` has 41 eligible plans | Hand binding is the common path for now |
| Severity and category | Severity 2 for 29 rules, 3 for 106, 4 for 2; none is 1. Five categories from critical waste to protective | A base severity per rule exists |
| Impact method | Direct measurement 18, baseline comparison 8, proxy estimate 63, qualitative only 48 | Only 18 rules could give a measured figure |
| Impact formula | `energy_impact.runtime_estimation` is a sentence, for example a waste formula in words | Not executable |
| Relations | 10 clusters cover 41 rules. 6 rules suppress others and 20 are suppressed. 6 sensor-health rules adjudicate points | Grouping data exists and is small |
| Playbooks | 26 playbooks, named by 133 cards: verify, remote fix, on-site service, confirm resolution, with typical time and cost | The case’s guide. The “confirm resolution” step is prose |
| Simulation sweeps | 29 cards carry `validation` records from EnergyPlus sweeps | Simulated, on one fleet and one gating set-up |
| Data package | A Cargo package with each rule’s graph, vectors and card, the point dictionaries and the vocabulary. It holds “no routine bundle, no diagram, no playbook and no cluster” | The node cannot get playbooks or clusters from its pinned dependency today |
| Replay | `oce-replay` drives an engine from recorded frames with an explicit missing-sample policy and a bit-exact trace | The same program runs live and over history |
| Commissioning comparison | `oce-verify` compares computed outputs with trended outputs inside a tolerance, with a `maxGap` rule for stale trends | Basis for sequence conformance findings |
| Structural diff | `oce-diff` compares two revisions of a graph and tells a retune from a logic change | Half of behavioural version control |
| Kelva | `kelva-faults` is an empty placeholder crate. The thin-slice issue stores one event per change of a rule’s result | Nothing to migrate |

Sources: the library’s `SCHEMA.md` (“The verified bar”, “The card”, “Clusters”, “Playbooks”, “The data package”, “Witnesses”), its design note on event counters, the engine’s `docs/host-responsibilities.md` and the design notes for replay, commissioning, trend gaps and diff.

## Scope and boundaries

The fault service owns the path from a rule’s output to a closed case. It owns no engine instance, no point and no alarm.

| Piece | Owner | The fault service’s part |
| --- | --- | --- |
| Rule logic, vectors, cards, playbooks, clusters | Library, at the pinned commit | Reads them. Never edits or forks a rule |
| Loading and running a rule, input qualification, snapshots, shedding | Runtime host (AIO-7) | Asks for a deployment, receives one output batch per accepted frame and one reason per frame not run |
| Points, samples, units | Points and drivers (AIO-8, AIO-15) | Reads samples for evidence. Writes nothing to equipment |
| Equipment, classes, relations, published revisions | Site model (AIO-9) | Reads the applicability table and the relations used for grouping |
| Recorded history and the frame source for replay | Histories (AIO-55, AIO-62) | Requests replay runs. Stores verdict intervals, not samples |
| Notification, routing, acknowledgement of alarms | Alarms (AIO-10) | Publishes case events. An alarm rule decides whether a case notifies anyone |
| Work orders | Outside maintenance systems | Light work items and webhooks, as decided |
| Sequences, shadow runs, divergence recording | Sequence deployment (AIO-31) | Receives conformance findings and gives them the case lifecycle |

Three limits follow from decisions already made.

- **A fault rule never commands equipment.** A deployment of kind fault rule has no route to the command authority. A response to a fault is a person’s action, an agent’s proposal, or a separate sequence with its own deployment.
- **The service works with AI off.** Detection, cases, grouping, re-test and reports use no model. Agents read and propose through the API with the same permissions as people.
- **No second rule engine.** A condition the service needs, such as a gate, is either a frame condition on one point in the gate language below or a rule in the library. Free-form expressions written on site are not offered.

## Selecting and binding rules for a site

Selection is a report before it is an action: for every rule and every piece of equipment it could fit, the node says whether the rule can run and, if not, exactly why. Nothing runs until a person enables it.

### The catalogue

The node takes the library as a pinned dependency and reads rules through its data package. A rule is identified by its bundle id and its content id together. The bundle id (`AHU-0016`) is what people say; the content id is what ran. A library update that changes a content id is a new rule revision on the node, not an edit to the old one. On the node every program revision is keyed by the SHA-256 of its CXF source, the program key; the content id and engine version are recorded as attributes of what ran, so an engine update changes neither the key nor the rule’s identity (AIO-17).

### The coverage report

The site model note already keeps an applicability table: the binder run for each program against each fitting unit, refreshed when a site model revision is published. The fault service reads that table and adds what only it knows. Each row is one rule on one piece of equipment, in one of these states.

| State | Meaning | What a person can do |
| --- | --- | --- |
| Does not apply | The equipment’s class or configuration is outside the rule’s scope | Nothing; shown only on request |
| Cannot bind | A required input has no accepted point, the binder refuses a tentative mapping, or an input is refreshed too slowly for the rule | Accept a point’s class in the site model, bind the input by hand, or give the point a faster poll class |
| Bound, no gate | Inputs are bound, but the card’s precondition has no recorded gate. The row names each optional condition that is still open | Record the gate or a waiver |
| Ready for trial | Bound and gated | Start the trial |
| In trial | Running over history or silently on live data | Read the trial report |
| Live | Opens cases | Pause, retune, retire |
| Paused or retired | Not running, with a reason and a name | Resume; an agent run that ended starts again only as a new deployment ([agent-tools.md](agent-tools.md), “Shadow runs of its own drafts”) |

**The missing facts, added up** (design lead, 2026-12-24, AIO-699). The report opens with what is missing, most useful first: “Discharge air temperature on 14 units: the only thing missing for 3 rules on each”. It groups the “cannot bind” rows by equipment class, the input’s class and the reason, and gives for each the units, the rules for which it is the only thing missing, and the rules for which it is one of several. It says “the only thing missing to bind” and never that the rules will then run, since each still needs its gate and its trial.

The report is the first thing an integrator sees after importing points, and it is the honest answer to “how much of this building is watched”. It counts the equipment with at least one live rule that answers, the live rules that answer and those without an answer, and the share of the catalogue that cannot bind, by reason. With a complete binding plan for 41 of 137 rules at library `37b6f1f4`, most rows on a first site will read “cannot bind” until the library’s confirmation work lands or a person binds by hand.

**A rule that runs and cannot answer** must not look like one that found nothing. So the row of a rule in trial or live also shows its answer now. If that is not evaluated, the row shows the reason, since when, and what it waits for: the gate condition and its point, the input, or the suppressor. The row always shows when the rule was last fully evaluated, or “never”. The count of live rules is split in two: those that answer, and **live without an answer**. A rule is fully evaluated at a frame that answers fault or clear. A live rule is in the second group when its last such frame is more than 7 days ago, or more than twice its warm-up span where that is longer (design default). It is there at once when this revision of it has never answered on this equipment, its trial included, and for as long as it is shed or parked. The time goes on across a restart, and it starts again when a paused rule is resumed. Only the first group counts as watched. The second is listed with its reasons, and nobody is notified: a heating rule in summer belongs there too, and its reason says so.

**How fresh an input must be.** A fault must not rest on one or two readings that were only held. So a polled input that feeds a delay is accepted only when both hold (design defaults):

- its poll period is at most a third of the shortest delay on its path to the fault output;
- its stale-after is shorter than that delay.

For AHU-0039, with delays of 15 s, that is a poll of 5 s or faster and a stale-after under 15 s. At a poll of 5 s the point’s own stale-after, three missed refreshes, is 15 s and not shorter, so the binding has to ask for a stricter one. Otherwise the binding is refused, and the report says “cannot bind: input refreshed too slowly for this rule”. An input that arrives on change of value is not bound by this: one reading may carry the verdict, because the subscription says that nothing has changed, and the gap check of the runtime host covers a lost heartbeat. The fault service works out the refresh that each input needs (AIO-208), and the driver binding refuses what no poll class can meet (AIO-189).

### Binding

Binding follows the accepted decisions without change. The binder decides where it can. A person may bind an input by hand when the binder refuses; the binding is recorded with their name and still checked for kind, unit and range. Bulk binding stays binder-only. A binding is an immutable revision, and a published site model revision that undercuts it leaves the rule running and flagged “needs rebinding”, as decided for fault rules and shadows.

### Site tuning

A card’s parameters carry defaults, and the cards expect retuning: a threshold for a coarsely quantized point, a delay for a slow plant. On the engine, setting a parameter restarts the run and clears state. Tuning a fault rule therefore creates a new deployment revision with its own trial evidence, the same rule as for sequences, and it is made through the control section of the site configuration like any deployment change (AIO-17). The retuned rule keeps its bundle id and gets a tuning record: which card parameter, which value, who and why. A retune can be compared with the default over the same history before it goes live; see “Behavioural version control”. Tuning is built by AIO-950, at v0.10.

A **proposed tuning** is a set of values that no deployment has yet: an agent’s proposal, or what a person took from a file pack. When a rule is first deployed with one, the values are in its first revision, so its trial judges the tuned rule. The tuning record is made with that deployment, in the name of the person who started it, and says where the values came from.

### Enabling in bulk

An integrator enables rules by family and equipment template, not one row at a time: “every air handler rule that is ready for trial, on all air handlers”. The trial and the gate still apply per deployment. An agent may prepare such a set and propose it; a person starts it.

**One step starts a set in trial**, from v0.5.1 Faults (owner decision of 2026-12-21, AIO-949). It never makes a rule live. The rest is the design lead’s, 2026-12-21.

1. **Choose** by rule family or named rules, and by equipment class or named equipment, inside the person’s grant. A rule that runs per point makes one pair for each point of the chosen equipment that it fits; naming points narrows that to them.
2. **Preview.** A read that stores nothing. It lists every pair of rule and equipment (or point, for a rule that runs per point) as ready, already deployed (in trial, live or paused), or not ready with the coverage report’s reason or the missing gate. It also shows the first reads each network would carry and what the set adds to the memory and processor budgets.
3. **Start** names the ready pairs and the digest of the model section they were previewed on. A site model published since refuses the whole start (`trial_set_model_changed`). Nothing is started that the request does not name, so a start never widens. It records no gate and no waiver.

**The set is one record** with one actor and one reason, and the audit trail has one entry for it. It holds every pair with what happened to it, and each deployment links to it. That record is the result document. It is kept with the deployments and does not expire with the job that ran it.

**Bounds.** At most 500 pairs in one set, and one set at a time on a site. The eight first rules on a dozen air handlers and 200 terminal units make 7 × 12 + 200 = 284 pairs, so a first site fits. Grouped by rule, 500 pairs are about 16 KB of a request that may be 64 KiB. A larger choice is refused at the preview, with its count.

**Tuned values in a set**, from v0.10 with tuning itself (AIO-950); before that a start that carries a value is refused. A choice taken from a file pack may bring a proposed tuning, up to 32 parameters for a rule and class ([engineering-commissioning.md](engineering-commissioning.md), “Fault rule choices in a pack”). The preview shows each value beside the card’s default, and the start names every value with its unit, once per rule and class. They count toward the request: a start is at most 48 KiB as sent, so with 500 pairs about 32 KiB are left, some 500 values at about 60 bytes each. A larger one is refused at the preview, with its size. A pair already deployed keeps the values it has: changing those is a retune, never part of a set.

**Pace.** What a set can overload is the field network: a deployment stays in Warming until each input has been good once since the instance started, for at most 5 minutes ([runtime-host.md](runtime-host.md), “Instance states”). An input that already has a good sample costs no read. For the rest, starting everything at once can fail by itself: 300 pairs with four unread inputs each are 1,200 reads, which is 2 minutes at 10 requests a second and nearly 7 at 3 a second, past the Warming limit. Both rates are only illustrations; the network’s own budget decides. So pairs start in batches of at most 25, and the next batch waits until each input of the last one has been read or its pair’s Warming limit has passed. A batch is then at most about 100 such reads: 10 seconds, or 33 at the slower rate. The reads use only what the network’s request budget has left after the enabled plan, so a set never makes a poll class late. Where that is too little, pairs run past the limit and say so, as after a restart. A set ends after 2 hours at the latest, and pairs still waiting read “not started: out of time”.

**Each batch** is loaded and checked against the runtime host’s admission limits first. Then one short transaction checks each of its pairs again and creates the deployments of those that pass, as one site revision that names the set. The configuration bundle that comes before a control change is taken once, before the first batch, and not again for each; if it fails, the set does not start. What the second check can find:

| Found at the second check | Result for that pair |
| --- | --- |
| Someone has deployed it since | Already deployed |
| Its gate, an installation fact or its waiver was removed or changed | Not started: no longer ready, with which |
| The binding no longer holds | Not started: with the binder’s reason |
| A tuned value is not one its parameter may take: type, unit, finite, the card’s range where it has one | Not started: with the value and the limit |
| The host refuses it: memory, processor, load | Not started: with the numbers |
| The person’s right or access window has ended | Not started, and so is every pair still waiting |

A site model published while a set runs does not stop it: each pair left is checked against the new model and starts only if its binding still holds. One pair that fails undoes no other. A person with Fault work may stop a set: pairs still waiting are not started, and those started stay in trial.

**Sent twice.** The start carries an `Idempotency-Key`, kept in the set’s record. The same key with the same body returns that set, however far it has come, and starts nothing. Another key finds the pairs already deployed.

**A restart halfway** ends the set. At start the node marks each pair that had no deployment “not started: node restarted”, and nothing resumes by itself. Deployments already created come back as any deployment does. The person previews again, and the started pairs read “already deployed”.

**What starts** is silent running. The set queues no history replay; a person may run one on any of its deployments.

**A proposal** from an agent holds the choice and the agent’s reasons, never a preview to act on. The approver gets a fresh preview and starts what it lists, in their own name.

The tests are: a set with a ready pair, one with no gate, one that cannot bind and one already deployed, each in the result; a pair the host refuses halfway; a waiver that is removed and a right that ends between two batches; a restart halfway, then the same request again; the same request twice, at once and after the end; two sets at once; a site model published between preview and start, and one published during the set; 501 pairs; a rule that runs per point, chosen by equipment and by named points; a value outside its range, one in another unit, a start with values one byte over the bound, and any value before tuning exists; a bundle that fails before the first batch; a network with almost no request budget left; an agent that starts a set, refused.

### Site-written fault rules

A fault rule written on site, by a person or drafted by an agent, enters the node the way a site sequence does and then follows every rule of this note (AIO-178; loose ends doc).

1. **Source.** Written in the engine’s authoring text form; the node emits CXF with the pinned engine and keys it by the program key.
2. **Shape.** The same outputs as a library rule: the fault output and optionally a window-valid output. It never writes equipment. It declares its inputs and a tick from the periods the host accepts for fault rules.
3. **Evidence.** Its own vectors, at least one case that must raise the fault and one that must stay clear (decided 2026-12-19). The node replays them at admission and after every engine change. A test kept from a replay with a forced input is not one of them ([engineering-workflows.md](engineering-workflows.md), “Keeping a replay as a test”). Its evidence level is “site”, shown wherever the rule appears.
4. **Gate and trial.** Unchanged: a gate or a named waiver, a history replay, the silent run, and a named person makes it live.
5. **Agents.** An agent at autonomy 4 may draft a rule and its vectors, and with the right Shadow own draft start its silent run; only a person makes it live.
6. **Cases.** The same lifecycle and re-test. The author sets severity 2 to 4; severity 1 needs a person’s named approval.
7. **Impact.** Shown only when measured, never estimated, since no card range exists.
8. **Library path.** A site rule may be exported as a contribution to the library, reviewed there under the library’s rules. The node never changes a library rule.

Build milestone: v0.10 Sequences, beside site sequences.

## Running a rule: clock, gates and the verdict

A rule runs as one engine instance per piece of equipment in the runtime host, at the tick its vectors were verified at, and the service reduces each frame to fault, clear or not evaluated.

### The clock

A rule’s evidence holds at one clock step, so the deployment takes its period from the bundle’s vector file and offers no other. Frames that run on time carry planned times, whole periods from the start of the instance, which is what the eight sampled-counter rules require and what the runtime host note already does.

**Settled with the runtime host. That note offered** periods of 1, 2, 5, 10, 15, 30 and 60 seconds. 46 rules are verified at 300 seconds, one at 150 and one at 180. Running them at 60 seconds would run them outside their evidence, and for the rules that sample it changes what they measure, so admission refuses any other period for those. The recommendation is that the host accepts 150, 180 and 300 seconds for fault rules. This is recorded on AIO-7 as an amendment to the accepted note: the host also accepts 150, 180 and 300 seconds, for fault rules only.

### The engine pin

The engine side’s position is that a host takes its engine commit from the library’s `ENGINE_PIN`, because every rule’s stamp holds for one engine version. The library is verified on engine 0.12.0 at `2fc24871`. The Kelva repository’s `ENGINE_PIN` names the same commit, and the gate’s pin check holds the two equal (AIO-75), so neither moves without the other.

### Three answers per frame

| Answer | When | Shown as |
| --- | --- | --- |
| Fault | The frame ran, every gate held, and `yFault` is true | Fault |
| Clear | The frame ran, every gate held, and `yFault` is false | Clear |
| Not evaluated | Anything else, with one reason | Not evaluated, with the reason. Never as clear |

The reasons for not evaluated are a closed list, checked in this order. The first that applies is recorded.

1. **Not running.** The instance is loading, warming, parked, shed under overload, or paused by a person.
2. **Input held.** The runtime’s input gate refused the frame: a required input is stale, down, out of range, never read, or reported faulty by its device. Where the binding says so, out of service counts too.
3. **Engine refused the frame.** The inputs passed the gate, and the engine refused the frame with a typed error, which is recorded. The next frame starts fresh, except for a daily rule. It is a sign of a defect and not of the weather (2026-12-19; AIO-69). Library v0.3.1, the pin from AIO-610 on, guards the divisor of the ten rules that the amendment after library #322 names, AHU-0006, AHU-0021 and AHU-0030 at equal outdoor and return air among them, so no refusal is expected of those ten. RTU-0007 has no guard and is not in the first set: it still refuses a frame when the host’s baseline breaks its point contract, until library #329. From engine 0.14.0 the verifier also replays every vector in checked mode and fails a vector that checked mode refuses (engine #1279), so after that a verified rule is not refused on a host in normal operation. The first refusal of a series is an event with the engine’s error, and so is the first one with another error. Every refusal is counted for its instance in node health, and the next event says how many there were since the last (build lead, 2026-12-19, to be confirmed by the design lead).
4. **Restarted.** The rule started fresh, after a restart, a hold, a missed reading or a panic, and has not yet run for its warm-up span (runtime host note, “Continue or start fresh”). The first frame after a restore counts too, and so does the day’s close of a daily rule that did not run from local midnight. A daily rule restored without a missed slot keeps its day under the four conditions in the runtime host note.
5. **Input judged invalid.** A sensor-health rule that adjudicates one of this rule’s points is in fault with the verdict `invalid_while_active`.
6. **Gate unmet.** The recorded precondition gate is false, a point of it is not good, or it has not been open for the warm-up span yet. After a fresh start reason 4 is recorded instead.
7. **Rule’s own gate false.** An output the rule declares as an evaluation gate, such as `yWindowValid` or `yLoadOk`, is false. It does not replace reason 4: a rule answers clear only when its warm-up span has run and all these outputs are true. VAV-0007, VAV-0008 and VAV-0009 add up evidence before they can judge. While their ready outputs are false, this reason is shown as “not enough evidence yet”.
8. **Excluded.** A person marked the equipment as under test, in maintenance or being commissioned, with an end date.
9. **Suppressed.** A rule listed in this rule’s `suppressed_by` is in fault on the related equipment. The open case of this rule, if any, is marked and does not escalate.
10. **Suppressor unavailable.** A rule listed in this rule’s `suppressed_by` cannot answer on the related equipment: it is not running, not evaluated, or has given no answer for two of its own periods. No case is marked.

After reason 9 or 10 ends, the rule must run for its warm-up span again before an answer counts, as after a gate opens, because the engine ran on meanwhile and a persistence timer may have filled. That span is recorded under the same reason.

The engine still runs the frame in cases 4 to 10, so the rule’s timers and windows keep their state as its vectors assume. Only the answer changes. Whether a rule’s internal state should be held or reset when a gate drops is a property of the rule, and several cards say which; the service follows the card and does not choose.

### The precondition gate

Every card states a precondition the host must enforce, and none of it is machine-readable. Examples from the cards: the supply fan is running; the unit is occupied; the chiller is loaded and settled; the speed feedback is a real drive readback and not the command echoed. Some of these are conditions on a point each frame. Some are facts about the installation that a person confirms once.

The service records both kinds on the deployment.

- **A frame condition** is a test on one bound point: a Boolean point is true or false, an operating state is one of a set (through the site's map of its own codes to G36 OS#1 to OS#5), a number is above or below a value, or the point is known (bound and good, any value). A number test names its unit, and the binding converts the point to it, so a loop output read 0 to 1 is compared in percent. A condition may add `steady_for_s`: the point's value has not changed for that long, which is how G36's delay after a state change is written; its clock starts again at every change of value. It may instead add `held_for_s`: its test has been true continuously for that long; its clock starts again when the test turns false. A condition has at most one of the two. Both count frame times, and a point that is not good or a fresh start of the instance starts the clock from zero. These clocks, and the moment at which the gate opened, are saved with the rule’s snapshot, so a rule that continues after an orderly stop continues with its gate. The same holds for everything else that the node times for a rule, such as the span that runs again after a suppression: it is in the snapshot, and a snapshot without it is not restored (design lead, 2026-12-24, AIO-77). A point is not good when the input gate would refuse it as an input of the rule. Its point is on the unit the rule runs on, or on the air handler that serves it, by the site model's feeds relation. A condition may be optional, where a unit may have no such point; see “When the unit has no point”. A gate is a short list of these, all of which must hold. There is no arithmetic between points; that is the whole language. While AHU-0039 is in fault on an air handler, a condition on the same fan status point counts as not good, because the card of AHU-0039 asks the host to withhold every rule gated on a status it cannot trust. Where AHU-0039 is not deployed nothing guards this, and each fan-gated entry says so.
- **A gate must have stayed open for the rule's warm-up span** before an answer counts (`gate_open_for_span`). The gate opens when every condition holds, its `steady_for_s` or `held_for_s` included, so the two add up: an operating state steady for 1800 s and a span of 1800 s wait an hour after each change, as G36 waits its ModeDelay and then its alarm delay. Until then the answer is not evaluated, reason gate unmet; “restarted” is kept for a fresh start of the instance. Without this, a persistence timer that ran while the fan was off could fault the moment the fan starts.
- **An installation fact** is a statement a named person confirms at binding, such as “speed feedback is a drive readback”. It is recorded with the name and date and shown on every case.

A rule cannot leave trial without a gate, or without a named person recording that the card’s precondition needs no frame condition on this equipment and why. The service ships a suggested gate per rule where the card’s wording maps onto a point class, so an integrator confirms a gate far more often than writing one.

**When the unit has no point for an optional condition.** Seven rules carry one: freeze protection (AHU-0002, AHU-0003, AHU-0015 and AHU-0028) and ventilation override (AHU-0006, AHU-0021 and AHU-0030). None of these rules reads that state as an input: their graphs take only the points that the card lists. So the node feeds them no value for it, and invents none. The state only decides whether the node counts the answer. Their cards ask for no verdict while the state is unknown, so a person makes one of three choices when they record the gate. None is preselected. The first two make the state known. The third does not: it departs from the card, on owner decision 2 (a named person’s waiver with a reason), and an answer given then, fault or clear, can be wrong.

| The unit | The person | In every frame |
| --- | --- | --- |
| Has a point | Picks it | The condition is tested. A point that is not good makes the gate unmet, and the node never falls back to the fact or the waiver by itself. Where the point stays unusable, a person may waive the condition instead |
| Can never be in that state, for example an air handler without a freeze protection sequence | Confirms the fact that the gate file names, `no-freeze-protection` or `no-ventilation-override` | The condition counts as held |
| Can be in that state, and has no point | Waives this one condition, with a reason, for example that such runs are rare and shorter than the rule’s alarm delay | The condition counts as held, and the other conditions still have to hold. The waiver, with its reason and the person’s name, is shown on every case of the rule, in a findings report and on its coverage row |

Until one is chosen, the coverage report says “bound, no gate” and names the condition, and the rule cannot start its trial. Only an optional condition can be waived alone. A waiver of the whole gate stays possible, but it cannot go around this choice unseen: it names every condition it sets aside, the optional one too, and shows them in the same places.

**A choice has no end date, and it can be changed while the rule runs** (design lead, 2026-12-24, AIO-77). A waiver rests on how the unit is built and run, and that does not end on a day. An end date would do one of two harms: the rule stops answering on a day that nobody is looking, or it goes on under a waiver that has run out. So the coverage report shows the age of each waiver instead, and lists the waivers together for a review. A named person with Fault work changes a choice by recording the gate again, with a reason. For a rule in trial or live, a choice can be replaced and never only removed; who wants none pauses or retires the rule.

- **A live rule stays live.** The new gate holds from the next frame, and its warm-up span runs again before an answer counts, reason gate unmet. No new trial is needed, because the rule, its inputs and its values are the same.
- **An open case stays open.** The change counts as a change of the commissioning facts, so a re-test starts again (the amendment “For every rule, a clear after a binding or commissioning change is not proof of a fix”). The case keeps the gate it was opened with.
- **A trial counts from the beginning again,** because its figures were taken under the other choice.

This is stricter than the first draft, which let one fact, that such runs are rare, stand for both of the last two rows of the table (design lead, 2026-12-24, AIO-77).

**The suggested gate file.** The suggested gates are one data file, `fault-gates.json` (format `kelva/fault-gates/v1`), with an entry for each of the 41 rules that have a complete binding plan at library `37b6f1f4`. The draft is [`fault-gates.json`](fault-gates.json) beside this note; the build moves it into `kelva-faults` (AIO-77). Each entry quotes the card’s precondition and operating states and holds the gate or the reason there is none, the installation facts, the kinds of period a person should mark as excluded, the card obligations the gate does not express and how the node handles each, the parameters to set per site, and the role of every output (verdict, evaluation gate or diagnostic). The file says once that the gates are Kelva’s reading of the cards, not the library’s. The file defines its keys. The runtime’s list of admitted rules is derived from it, so a person records having read a card in one place: a rule is admitted when its `tier` is first, or operating-state with an operating state point bound, its `gate_complete` is true, and every output has a role. An entry with `gate_complete` false says why it must not be admitted yet (AHU-0004, AHU-0017, AHU-0022, AHU-0034, AHU-0037, HW-0001, HW-0009). A rule is offered on a piece of equipment only where every gate point that is not optional is bound and every rule in its `suppressed_by` is bound and live there; otherwise the coverage report says which point or suppressor is missing. So AHU-0002, AHU-0003 and AHU-0030 are not offered where AHU-0028 cannot run for want of the damper command, and VAV-0003 is not offered without its heating loop point. It is replaced in place by the library’s host contract when that lands, with no dual read.

**The first set (owner decisions, 2026-12-20).** A new site is offered eight rules first, and v0.5.1 proves them end to end: AHU-0039, AHU-0016, AHU-0028, AHU-0025, AHU-0030, AHU-0002, AHU-0003 and VAV-0003. AHU-0022 was the ninth and is held out until the library fixes it (library #327): it never reports hunting that is present from engine start, and it reports hunting that begins after two calm hours for under half an hour, then reads no fault while the hunting goes on. Offering it would show a coverage the node does not have. Its entry stays in the gate file, not admitted. Their gates rest on a supply fan status; AHU-0039 needs no frame condition. AHU-0028 also needs the outdoor damper command to be known, AHU-0002, AHU-0003 and AHU-0028 carry the optional freeze protection status, and AHU-0030 the optional ventilation override (no library row fits yet). VAV-0003 needs the fan status of the air handler serving it and the zone's heating loop output below 0.5% for 5 minutes: on the bench prototype, every zone opened a false case in fault-free morning warm-up without that condition, because a zone held at its heating setpoint with reheat open is inside the rule's satisfied band, and none did with it. The condition costs one of the card's diagnoses, a loop that keeps heating alive in a satisfied zone, which is not found while the loop calls for heat; a false case in every zone each morning is worse, and the lasting fix is in the rule's satisfied band. The library has no dictionary row for that point yet, so it is bound by hand. The library is moving the band itself (library #324): a zone that is still warming up to its heating setpoint will no longer count as satisfied. When that fix is in the pinned library, the bench checks whether the heating loop condition can go. AHU-0028 is in the set because it suppresses AHU-0002, AHU-0003 and AHU-0030. A prototype of the bench plant, replayed through the engine’s own replay, tripped all eight on an injected fault and kept them quiet in fault-free seasons; its record is on AIO 77. It tripped AHU-0022 on nothing injected, and the library lead traced that to the rule, not the plant: sustained hunting raises the rule's 2 h baseline as well, so its ratio test holds only while that window is still calm. Fourteen air handler rules gated on the operating state (AHU-0005 to AHU-0015, AHU-0021, AHU-0032, AHU-0033) ship their gates in the same file and are proven in v0.6. Where the BMS has no operating state point they wait for the library's classifier program (library #326), which starts with a design note and has no release yet. The other 19 have an entry with the reason they wait: a gate the language cannot write (AHU-0017, AHU-0034, AHU-0037), logic that changes at engine 0.13.0 (AHU-0004), a rule the library is fixing (AHU-0022), or plant the v0.5.1 bench does not model.

**Where the operating state comes from (owner decision, 2026-12-20).** From the BMS where it exposes one, bound to the library's `Operating_Mode_Status` row. Where it does not, from a library program that classifies the state from the valve and damper commands, which the node runs like a rule and publishes as a point. The node writes no such logic of its own. Until the library has the program, the operating state rules run only where the BMS exposes a state.

This is the weakest part of the design, because the suggested gates are this project’s reading of prose. The lasting fix is in the library: a card that declares its gate as data, or a rule that takes an enable input the binder can bind. The library’s own event-counter decision already names an enable input as a follow-up. See “Requests to the library and engine”.

### What is stored

Per frame the service stores nothing. It stores intervals: for each deployment, a run of frames with the same answer and reason becomes one row with a start, an end and a frame count. A rule that is clear for a month is one row. Changes of answer are also published as events, which is the event the thin-slice issue already records.

## Trial before live

A rule opens cases only after it has run on this building’s data without doing so, and a named person has read the result. The trial has two stages and one report.

### Stage one: history replay

Where recorded history exists for the rule’s inputs, the node replays it through the same program, binding, parameters, gate and input policy that will run live. This uses the engine’s replay crate and the frame source the histories note will define (AIO-62). The replay applies the live input rules to recorded samples: a sample that would have been held live is a missing sample in replay, never a filled one.

History is usually the limit. A new node has no history, and the trends exported from a building management system (BMS) are often 15 minute interval data. A rule verified at a 60 second tick cannot be replayed honestly from 15 minute samples, so the replay refuses a source slower than the rule’s tick and says so. It does not interpolate.

### Stage two: silent running

The rule runs live and records its answers, but opens trial cases that notify nobody and appear only in the trial view. Silent running is the stage every rule can do, and on a new site it is the only one.

### The trial report

The report states what happened and does not claim an accuracy.

| Figure | Meaning |
| --- | --- |
| Span and frames | How much time the trial covered, and how many frames ran |
| Evaluated share | The share of frames that gave fault or clear. A rule that is not evaluated 95% of the time is telling the integrator the gate or a binding is wrong |
| Not evaluated, by reason | Where the rest went |
| Last fully evaluated | The last frame that answered fault or clear, for this rule on this equipment. A frame answers only when the warm-up span has run and every gate has held, so a rule that ran with its gate shut was not evaluated |
| Episodes | How many times the rule would have opened or reopened a case, and for how long |
| Episodes too short to judge | Runs that ended before the rule’s own delay could expire, counted apart from clears |
| Conditions seen | Whether the trial included the operating states the rule applies in, for example any cooling season hours for an economizer rule |
| Labels | For each episode a person looked at: real fault, false alarm, or cannot tell |

**On the phrase “false positive rate”.** A rate needs ground truth, and a live building has none until a person checks. The report therefore gives an episode rate, such as episodes per unit per month, and a false alarm share only over the episodes a person labelled. A rule with no labelled episodes has no false alarm figure, and the report says that instead of showing zero.

### Going live

A named person with Fault work ([settings-and-rights.md](settings-and-rights.md)) makes a rule live, per deployment or for a reviewed set. The proposed defaults are a silent run of 7 days and at least 1,000 evaluated frames, both settable per site and per rule. An agent may replay a rule over history and read reports, and may propose enabling a rule or a set of them, to start a trial or to go live, and a retune. It labels nothing and makes nothing live, and it starts no trial but a silent run of a rule that it wrote itself, under a grant (owner, 2026-12-24, AIO-157; [agent-tools.md](agent-tools.md), “Shadow runs of its own drafts”). Making that rule live removes the run’s end date in the same publish. This mirrors the decision that only people promote a sequence, with a lower bar because a fault rule cannot write.

A rule that is live keeps its trial report, and the same figures keep accumulating as running statistics, so the question “is this rule still worth its noise” has a standing answer.

## Episodes and the fault case

A case is one rule's finding on one piece of equipment, or on one point for a rule that runs per point, from first detection to proof of repair. It is the unit of work that passes between the operator, the technician, the engineer and the owner.

### From answers to episodes

An episode is a continuous stretch of fault answers. Two details keep episodes from flapping.

- A stretch of not evaluated inside an episode does not end it. The episode ends only on a clear answer, so a sensor dropout during a fault neither closes the case nor starts a second one.
- The rules carry their own persistence, typically 15 to 30 minutes, so the service adds no delay before opening. It adds a settle time before treating a fault as gone: a case with no fault answer is “quiet”, not closed.

### One case per rule and equipment

The first episode of a live rule on a piece of equipment opens a case. For a rule that runs per point, the point takes the place of the equipment here. Later episodes of the same rule on the same equipment join that case while it is open, and for a recurrence window after it closes, proposed as 30 days. A case therefore shows a history: how many episodes, how many hours in fault, when it last recurred. That history is what separates a nuisance from a failure.

### States

| State | Meaning | Who moves it on |
| --- | --- | --- |
| New | Opened by a rule; nobody has looked | Anyone with Case triage, by acknowledging |
| Acknowledged | A person owns the next step | The owner of the case |
| Diagnosed | A cause from the card’s list, or a written one, is recorded | A person with Case triage |
| In work | A work item exists or a webhook went to the maintenance system | Whoever raised it |
| Fix claimed | Someone states the repair is done, with a note | A person with Work items, or the maintenance system through the API |
| Re-test | The rule must now show clear under conditions that exercise it | The service, by itself |
| Closed, verified | The re-test passed; a receipt is attached | The service |
| Closed, unverified | A person closed it without a passing re-test, with a reason; “rule replaced” is one (see the amendment after library #209) | A person with Case triage |
| Dismissed | Judged a false alarm, a known condition or a duplicate, with a reason | A person with Case triage |
| Snoozed | Set aside until a date, with a reason | A person with Case triage |

A case may skip states: a small site acknowledges and fixes in one step. It may not skip the record of who did what; every move is a case event with a name, a time and a note. A case reopens by itself if the rule faults again during re-test or inside the recurrence window.

### Evidence

When a case opens, the service freezes what a person or a later audit needs to reproduce the finding.

- The rule’s bundle id, program key, content id, engine version, parameter values and tuning record.
- The binding revision by its bn\_ id, the site revision number with the model section’s digest, and the gate, with its installation facts and each waived condition: the reason, the name and the date.
- The input samples from before the onset, long enough to cover the rule’s warm-up span, through to the first fault answer, with their quality.
- The answers and reasons over the same span, and every declared output of the rule.
- From AIO-878 (v0.7 Diagnose), a snapshot of every output connector of the rule instance, read on its scan thread after accept in the frame of the episode's first Fault answer, for the case page's “Why” tab. It is not the frame where the fault output rose, which can come while the answer is still “not evaluated” (AIO-909). One per episode, at most 64 KiB, at most 16 per case (the opening episode's and the 15 most recent); a case opened before then has none ([graph-views.md](graph-views.md), amended 2026-12-21).

Because the engine is deterministic and the inputs are stored, the node can replay that span and get the same outputs bit for bit. The evidence is a reproducible run, not a screenshot. Evidence for later episodes is added to the same case, bounded in size per case.

### The playbook and the work item

The case shows the card’s description, its ranked possible diagnoses and the playbooks the card names, with the playbook’s typical time and cost. The playbook’s four steps map onto the states: verify (Acknowledged to Diagnosed), remote fix and on-site service (In work), confirm resolution (Re-test). A work item is the light record already decided: a title, the case link, an assignee or a webhook delivery, and a status the outside system can update.

### Re-test and the receipt

A repair is proven by the rule that found the fault. After “fix claimed”, the case needs a continuous run of clear answers of a set length, during which the rule was actually evaluating, in the operating states the rule applies in. Time spent not evaluated does not count. A rule that only applies in free cooling cannot be re-tested in January, and the case says so: “waiting for conditions”, with the conditions named.

The proposed default length is the larger of 24 hours of evaluated time and three times the rule’s longest delay or window. For a cluster, the library says repair of the shared cause should clear members within 24 to 48 hours, so cluster cases use 48 hours.

The receipt records the span, the evaluated time, the answers, the rule and binding identities, and who claimed the fix. It is the “re-test receipt” the issue asks for, and it is exportable with the case.

## Grouping, suppression and severity

The service groups and silences cases only on relations the library declares and the site model holds. It does not infer that one fault caused another.

### Three declared relations

| Relation | In the library | What the service does |
| --- | --- | --- |
| Suppression | 6 rules list others they silence; 20 list rules that silence them. The largest: the mixed air temperature envelope rule `AHU-0028` silences 13 rules that depend on the same readings | While the suppressing rule is in fault on the related equipment, the suppressed rule’s answer is not evaluated, reason “suppressed”. Its open case, if any, is marked and does not escalate |
| Adjudication | 6 sensor-health rules name the points they judge (their bindings pass the device’s fault flag for those points, with a reason), with a verdict of `invalid_while_active` or `ambiguous` | `invalid_while_active`: every rule that reads that point on that equipment is not evaluated. `ambiguous`: consumers keep running and their cases carry a warning that a redundant pair disagrees |
| Cluster | 10 clusters, each with a trigger rule, member rules and one playbook | When the trigger and at least one member have open cases on the same equipment or the equipment it serves, they are shown as one group under the trigger, with the cluster’s playbook. Each case keeps its own evidence and its own re-test |

“Related equipment” needs a rule the library does not state today. Most relations are within one unit. Some cross units, for example a zone rule in a cluster with a system rule, and for those the service follows the site model’s accepted `feeds` relation and no other. A cluster is a way of showing cases together and never closes a case; a trigger alarm alone does not establish the cause, as the library says.

A suppressed or adjudicated answer is recorded as not evaluated, not as clear, so a re-test cannot pass while its inputs are in doubt.

### What is left out on purpose

No ranking of causes by learned statistics, no automatic root cause across unrelated equipment, no merging of cases from different rules into one. These are where a diagnostic agent or a commercial analytics service can add value through the API, working from the same cases.

### Severity

A case’s severity starts from the card: 1 critical, 2 high, 3 warning, 4 info. No rule in the library is severity 1 today. Library #209 adds the first, the fail-to-start rules for fans. Severity 1 here means critical equipment, as in the alarms note; life safety is still not a supervisory node's job. Three things may change a case’s severity, each recorded.

- **A site override per rule or per equipment**, set by a person: a severity 3 fault on the operating theatre air handler may be a 2.
- **Escalation by time**: a case that stays unacknowledged or in fault beyond a site-set time moves up one level, once.
- **Recurrence**: a case that reopens more than a set number of times in the recurrence window moves up one level, once.

Severity orders the operator’s list and feeds alarm routing. It is separate from impact, which orders the engineer’s list.

### Snooze and dismissal

Both need a reason from a short list plus a note: known condition, seasonal, under construction, equipment retired, false alarm, duplicate. A snooze has an end date, proposed default 30 days and a ceiling of one year, mirroring the rule for operator overrides. A dismissal as false alarm is a label on the rule’s running statistics, so nuisance rules become visible in the coverage report. Snoozes and dismissals are operated fields in the configuration note’s terms (AIO-17): live, journaled, outside the publish cycle.

## Energy and cost impact

A case shows a computed figure only when it is computed from this building’s measurements, and otherwise shows the card’s published range with its basis. The service never multiplies a population percentage by a guess and presents the result as this fault’s cost.

### What the cards allow

| Card’s estimation method | Rules | What a case can show |
| --- | --- | --- |
| Direct measurement | 18 | A running figure from bound points, where the formula’s inputs exist on site |
| Baseline comparison | 8 | A figure against a recorded baseline period, once the site has one |
| Proxy estimate | 63 | The card’s range, labelled as an estimate from studies of other buildings, plus hours in fault |
| Qualitative only | 48 | The card’s description of what is at stake, plus hours in fault |

For every case the service can always state two measured facts: hours in fault and number of episodes. These alone rank most work sensibly.

### Why even the 18 need library work

The direct formulas are sentences on the card. `AHU-0016` gives its waste as the heating valve command times heating capacity plus the cooling valve command times cooling capacity. A person can read that; the node cannot run it, and it needs two capacities that are not points. Typing each formula into the node would be a second, unverified copy of library content.

The recommendation is that impact estimates become part of the bundle in executable form: either extra outputs of the rule graph, or a companion graph, with their inputs declared like any other. They then get vectors, a content id and a binding like the rule itself. Until the library ships that, the first release shows hours, episodes and the card’s range. This is the third library request below.

### Capacities and rates

A measured figure needs facts about the equipment, such as coil capacity or motor power. These belong in the site model as equipment attributes with a source: nameplate, schedule, estimate. The case shows which were used.

Cost is energy times a rate. The open core holds one blended rate per energy carrier per site, entered by a person, and says so on the case. Tariff structures, demand charges and bill reconstruction stay out, in line with the decision that billing calculation is commercial. Emissions follow the same pattern with one factor per carrier.

### Wording

Every figure carries its basis in words beside it: “measured from valve commands and nameplate capacity” or “range from a study of 151 buildings; not a prediction for this fault”. The library’s own playbooks already write this way.

## The findings report

A firm that looks for faults is paid when the owner acts on what it found, and the owner often reads only the report. So from v0.8.1 a person can choose fault cases over a period and issue one report that an owner reads without signing in (owner decision of 2026-12-21, AIO-924). It says what was found, how that is known, what it costs where the node knows, what to do, and what has been fixed. The rest of this section is the design lead’s, 2026-12-21.

### Choosing, previewing and issuing

1. **Choose** a place, a period and the cases: by hand, or by a filter on state, severity, equipment class or rule family. The period is whole days of site time, at most 400. A case belongs to it when the case was open at any moment of it, and a snoozed case is open. A case belongs to the place its equipment is in at the instant of the report, also when the equipment moved during the period. Trial cases are never in a report. The person sets the order; the default is severity, then hours in fault.
2. **Preview.** A read that builds the node’s part of the report as of one instant and returns it with its digest. It stores nothing. The person reads it and adds their words.
3. **Issue.** Names the previewed digest, and works for one hour after it. The node builds its part again as of the same instant and refuses in two cases (`report_preview_stale`): the digest differs, or a chosen case has changed state since, which it names. So nobody issues what they did not read, and no owner gets a report that calls a closed case open. The person’s words are kept for the next preview.

**As of an instant** means from what the node had received by then. A sample that arrives later is not in the report, even when it is about an earlier time. The node’s part holds the instant, the firm’s name and the logo’s digest, so what the person previewed is what is issued.

**Issued once.** The report, the audit record and the journal entry `report.issued` are written in one transaction. The `Idempotency-Key` is looked up before the preview is checked, so a repeat returns the first report even after the hour. Two people may each issue from one preview; those are two reports.

**Bounded work.** The number of cases is checked before anything is built. One preview or issue runs at a time for a person and two for the node, each for at most 20 seconds, and a person may ask for 10 a minute. Past that the answer is a typed “busy” with a time to try again.

**Stored for good.** An issued report never changes. A later one may name the report it replaces, and the old one then shows “replaced”, with the link, and stays readable. It is named by its SHA-256 and carries its format, `kelva/findings-report/v1`. Like a sealed history file it is read in the revision it was written in and never converted ([data-and-service-patterns.md](data-and-service-patterns.md), “What the freeze covers”). Reports are kept until a person writes a retention rule, which removes documents and keeps their rows with the digest. Together they may take 128 MB; at 80% the node raises a Medium node alarm, and at the limit issuing is refused with the reason. A report of 20 findings is about 100 KB by estimate, so that is more than 1,000 of them. The rows go into both kinds of backup bundle and the documents only into the full one, so the configuration bundle stays small. After a restore from that one a report reads “document not on this box”, with its digest. Reports are never in the site export.

### What it says

| Part | Content |
| --- | --- |
| Header | As for every report, with the instant it was built as of, who issued it, and the firm’s name and logo where the site has set them |
| Statement | A summary the issuer wrote, at most 4,000 characters, labelled as theirs. The node’s own figures never stand in it |
| Counts | The cases of the place and period in the five groups below, how many of each were chosen, and how many were not |
| What was watched | Live rules that answer and live rules without an answer (“The coverage report”), the equipment with at least one that answers, and the evaluated share in the period, because few findings mean little where little was watched. Also how many rules were in trial, whose cases are not counted here |
| Findings | One block per case, below |
| Fixed and verified | Each chosen case that is closed, verified, by a re-test that passed in the period: the receipt’s span and evaluated time, and the date |
| Notes | What the report does not claim: hours in fault are not a cost, hours not evaluated are not healthy hours, and a cause is one only where a person recorded it |

Each finding holds:

- the equipment and its place; the rule in the card’s words, with its bundle id, and “site rule” where it is one; the severity in force and, where it differs from the card’s, why;
- first seen; episodes, hours in fault and hours not evaluated in the period, and episodes and hours in fault since the case opened. Hours the node no longer holds answers for read “not known”;
- the impact, only where the node computed it from this building’s measurements, with its basis in words (“Wording” above). Until it can (AIO-344, v0.11) every case says “no estimate” and shows its hours. The card’s published range stays on the case page and is never in a report: an owner would read a range from other buildings as a figure about theirs;
- the cause a person recorded. Where there is none, the card’s possible causes, labelled as possible;
- the evidence at onset, in a second table with one row per case id and input: each input of the rule at the first fault answer, with unit and quality, and the gate that held, with each condition that was waived and why;
- the suggested fix, below;
- the state as of the report, below.

| Case state | The report says | Counted as |
| --- | --- | --- |
| New, acknowledged, diagnosed, in work, snoozed | That state; a snooze with its date | Open |
| Fix claimed, re-test | “Repair claimed on” its date, “not proven yet”; where the re-test waits for conditions, which ones | Open |
| Closed, verified, by a re-test that passed in the period | Fixed, with the receipt | Fixed and verified |
| Closed, verified, after the period | “Fixed after the period”, with the date | Fixed after the period |
| Closed, unverified | “Closed, not verified”, with its reason | Closed, not verified |
| Dismissed | Dismissed, with its reason | Dismissed |
| Fixed, then reopened before the instant of the report | Its state now, with both dates: when the re-test passed and when the fault came back | As its state now, never as fixed |

A group’s members keep their own findings, and each names the group.

**Where the suggested fix comes from.** From the issuer’s own words for that case, at most 1,000 characters, labelled as theirs. Below them stand the remote fix and on-site steps of the playbook the card names, labelled as the library’s and written once per playbook, however many findings point at it; where the build carries no playbook text, its name and id. With neither, the report says “no fix suggested”. The node never writes one.

**Names.** The issuer is the only person a report names. It is stored by id and named when it is read. Case notes, work item titles and who did what stay out. A written cause goes in as written, which is one reason the preview comes first.

**The issuer’s words are bounded together.** The API takes a request of at most 64 KiB, and 200 fixes of 1,000 characters would not fit. So the case ids, the summary and the fixes are at most 48 KiB as sent: 200 ids take about 7, which leaves about 200 bytes for each of 200 cases, or a full fix for each of 35 and the summary. A longer request is refused with its size (`report_words_too_long`), and the screen shows what is left while the person types.

**The firm’s name and logo** are two site settings that only an Administrator changes, and a report may leave them out. One pair serves one firm; the issuer’s own name says who is speaking. The name is field text of at most 120 characters. The logo is a file of the node’s file store ([file-store.md](file-store.md), AIO-979): PNG, JPEG or WebP, made again on upload under the rules every image there follows, at most 1,000 pixels a side and 512 KB after that, and never SVG.

- A report holds the name as text and the logo by digest, type and size, never its bytes. So the logo does not count toward the report’s size.
- A new logo changes no issued report: the file store keeps the bytes of a replaced file. Where the bytes were removed, or are not on this box after a restore from a configuration bundle, a report shows the name alone and says “logo not available”. Its digest still holds.
- After such a restore the setting names a file that is missing. New reports then carry the name alone, and the settings page asks for the image again.
- Only the page and the HTML file show the picture. An agent reads the document as JSON or CSV, with the logo’s digest, and is refused the HTML file.

### Who may issue and read one

Issuing needs Case triage over the whole place of the report, so its counts are complete; a person whose grant covers two buildings issues one for each. The preview needs Read over the whole place and nothing more, since it shows nothing a reader could not count; without Case triage it cannot be issued. An agent reads issued reports and may run the preview, inside its own grants and its sponsor’s; it never issues one. A person reads an issued report when they may read the whole of its place, since even its counts speak for all of it. To anyone else it is refused whole, never shown in part, and the list of reports leaves it out.

### Taking it away

The report opens in the one report view and exports as JSON and CSV, and as one self-contained HTML file that prints cleanly ([operator-workspace.md](operator-workspace.md), “One report view”). The person sends the file themselves: the node mails nothing here. In the file a case is named by its id without a link, so the file does not tell its readers the node’s address.

**The digest is not a signature.** It is printed in the file so that a person with access to the node can compare a copy with the report the node holds. It proves nothing to anyone else: whoever edits a copy can print another digest. The file says so in one line. The handover package is signed; a findings report is not.

At most 200 cases and 1 MiB, the issuer’s words included; a larger choice is refused at the preview, with the size. By the same estimate of 5 KB a finding, 200 findings are about 1 MB, so near the top the size is expected to refuse first. A report is written in one transaction, compressed, and 1 MiB is meant to stay inside the 50 ms that a write may hold the lock ([data-and-service-patterns.md](data-and-service-patterns.md), D4). AIO-924 measures that on the edge class and lowers the size if it does not hold.

### Cases the tests must cover

| Case | Expected |
| --- | --- |
| A period with no cases | A report that says so, with what was watched |
| No estimate; answers partly pruned | “No estimate” with hours; “not known”, never 0 |
| Closed unverified; fixed after the period | As above, and counted as fixed in neither |
| Fixed in the period and reopened before the instant of the report | Open, with both dates; not counted as fixed |
| Fix claimed; in re-test; waiting for conditions | Open, with the claim; never fixed |
| A trial case in the place and period | Not in the counts; the number of rules in trial is |
| Equipment moved to another building during the period | In the report of the place it is in now, and in no other |
| A point rebound while the case was open | The evidence is that of the opening; the re-test counts from the rebinding |
| A case acknowledged, reopened or closed between preview and issue | Refused, naming it |
| A place wider than the issuer’s grant, or a case outside the place, chosen by id | The ordinary refusal, which does not say whether the case exists |
| A reader limited to one floor opens a report on the building whose chosen cases are all on that floor | Refused whole |
| Markup, a formula or control characters in an equipment name, a summary, a cause, the firm’s name, or a card’s or playbook’s text | Text in every form |
| A sample received after the preview, about a time before it | Not in the report; the digests match |
| A rename or a new logo between preview and issue | Refused as stale |
| Late samples, a retune, a rename or a new logo after the issue | The report and its digest do not change |
| A preview issued after 61 minutes; the same key sent again after 61 minutes | Refused; the first report |
| Two people issue from one preview | Two reports, each with its issuer |
| A logo that is oversized, cut short, an SVG or not the type it claims | Refused at the upload; the setting keeps what it had |
| The logo’s bytes removed after the issue | The name alone, “logo not available”; the report’s digest holds |
| 200 cases with words of 48 KiB; one byte more | Issued; refused with the size |
| One mixed set of open and fixed cases | Golden JSON, CSV and HTML |
| A stored report whose digest fails on read | A typed error and a Node alarm; nothing is shown |
| 201 cases, or a document over the limit | Refused at the preview, 201 before anything is built |
| A third preview at once on the node; the store of reports full | “Busy” with a time; refused with the reason |
| An agent issues one, or asks for the HTML file | Refused: agent |
| A person with Read but no Case triage previews, then issues | The preview; refused: right |

## How cases reach alarms, operators, the API and agents

A case is published once, as a stream of case events, and every consumer reads that stream. Notification belongs to the alarm service.

### Alarms

A fault case is not an alarm. An alarm says a value is outside a limit now and wants a response in minutes; a case says something is wrong with how equipment performs and wants a repair in days. Mixing them is how fault detection gets switched off for noise.

The boundary below is agreed with the alarms and events note (AIO-10), which owns the alarm side. The owner decided its core on 2026-12-19, on a card in that note’s thread: one attention list over two kinds of record, and a case raises an alarm only when someone must act within a day.

- A rule’s output never becomes an alarm directly. The fault service makes a case, and one case is one row.
- The operator sees one attention list over alarms and open cases, built in the API. They stay two kinds of record. Card severity 1 to 4 maps to alarm priority Critical, High, Medium, Low as the starting value.
- Where a case needs someone within a day, the fault service posts a condition to the alarm service, keyed by the case, to get routing, escalation, notification and acknowledgement. Which cases post is a site setting, by default severity 1 and 2.
- Acknowledging that alarm means seen. It does not assign or close the case. The alarm clears when the case closes, is dismissed or is snoozed, and is posted again if the case reopens. While that alarm is an active Critical, a person who closes, dismisses or snoozes the case also needs Shelve Critical, as for every act that ends one ([alarm-handling.md](alarm-handling.md)); a close by a passed re-test does not. A case whose rule has stopped evaluating keeps its alarm.
- A person may attach an active alarm to a case as evidence. Attached alarms fold under the case and stop notifying while it is open, unless Critical. The service attaches nothing by inference.
- `kelva-faults` and `kelva-alarms` do not depend on each other. The fault service declares the small interface it needs to post a condition, and `kelva-node` wires it. Case events are appended to the node’s one journal, which lives in the bottom crate, in the same transaction as the case change (AIO-79).

### The operator and engineer views

The same cases, ordered two ways. The operator’s list is by severity and age: what needs a person today. The engineer’s list is by impact and recurrence: what is costing the most. From a case, a person reaches the equipment, the trend of the evidence, the playbook and the work item in one step each. The coverage report and the trial reports sit beside the lists, because “no cases” means nothing without “and this is what is being watched”.

### The API

The resources are the rule catalogue, coverage rows, deployments with their gates and trial reports, answer intervals, cases with their events and evidence, work items and re-test receipts. Case events are on the node’s event stream. A maintenance system reads cases and writes work item status through the same API, with a grant. Exports are plain: a case and its evidence as one document, and chosen cases as a findings report.

### Agents

An agent uses the same API under its own grant. The owner decided the limits on 2026-12-19: agents read, annotate and propose, and under a grant they may also triage cases of severity 3 and 4.

| An agent may | An agent may not |
| --- | --- |
| Read everything above | Make a rule live, pause or retire one, but for ending a silent run that it started and that is still its own |
| Add notes, attach analysis, and propose a diagnosis with its reasoning | Record a gate, an installation fact or a waiver |
| Draft a work item for a person to send, and propose rules to enable, a retune, or a dismissal or snooze of a case of severity 1 or 2 or one that holds a posted alarm | Close a case, or acknowledge, snooze or dismiss one of severity 1 or 2 or one that holds a posted alarm |
| Under a grant, acknowledge, snooze and dismiss cases of severity 3 and 4 that hold no posted alarm, with a reason and, for a snooze, an end date | Label an episode as a real fault or a false alarm in the field evidence |
| Run a history replay and read its report; read a findings report and run its preview | Change severity; issue a findings report; start a trial, but for a silent run of a rule it wrote, under a grant; import a file pack’s rule choices |

Each proposal is a record a person accepts or rejects in one step, and the acceptance is the person’s act in the audit trail. Triage by an agent is recorded as the agent’s act. An agent’s dismissal as a false alarm is counted apart from people’s labels in a rule’s statistics and is left out of exported field evidence, so a rule’s record on real buildings rests on what people confirmed. A person can reopen any case an agent set aside, and the agent stop switch ends agent triage with everything else agents do. With AI off, nothing in this table is missing from the product; only the proposals are.

One case-driven action stays out of scope here: an agent or a sequence acting on equipment because of a fault. That is a command, and it goes through the command authority under its own rules.

## Three things the node adds

All three reuse the case lifecycle: each produces a finding with frozen, replayable evidence, and a finding becomes a case. The fault service adds a source type; it does not add three more subsystems.

### Commissioning verdicts against the specified sequence

The accepted sequence deployment note defines continuous commissioning: the specified sequence runs in permanent shadow, and the engine’s commissioning verifier compares its computed outputs with the trended outputs of the real controller over a daily rolling window, inside a stated tolerance.

A failed comparison is a **conformance finding**: “the controller’s supply air temperature setpoint left the specified sequence’s envelope for 3 h 20 min on Tuesday”. It opens a case of source type conformance on that equipment, with the comparison receipt as its evidence and the divergent output named. It follows the same states. Its re-test is the next windows passing. Two cautions carry over from the verifier’s design: a stale trend can look like agreement, so the comparison sets a maximum gap and uncovered time prevents a pass; and a finding says the controller differs from the specification, not which of the two is wrong.

### Shadow execution beside an existing controller

A shadow deployment computes what a sequence would command and writes nothing. Its divergence report is the bar a sequence must pass before a person promotes it. The fault service takes one thing from it: a shadow that diverges persistently after promotion-grade agreement is a finding, usually that something on site changed. An agent run, one that an agent started and that is still its own, never makes one: its divergence stays in its report ([agent-tools.md](agent-tools.md), “Shadow runs of its own drafts”). Before that point, divergence is trial data for the sequence and belongs to its own report, not to the case list.

Fault rules get the same treatment in reverse. A new revision of a rule, or a retune, runs silently beside the live one. The service reports where their answers differ before the new one replaces the old.

### Behavioural version control

A record that a program’s wiring changed does not say what the change does to the building. The node can, from three parts that already exist.

1. **Identity.** Every rule and sequence revision has a content id, and every deployment records the binding, parameters, gate and engine version it ran with.
2. **Structural diff.** The engine’s diff crate compares two revisions and tells a retune from a change of logic.
3. **Behavioural diff.** The node replays the same recorded history through both revisions and compares answers: episodes added, removed, starting earlier or later, and evaluated share. For a sequence it compares outputs inside a tolerance.

The result is a change record a person can read before accepting a library update, a retune or an engine upgrade: “this revision would have opened 2 fewer cases on these 14 units over the last 90 days, and the same 9 otherwise”. The requalification pass the engine release order calls for at every pin advance is this same replay, run over every live deployment: the rule’s vectors and the last 24 hours of history, with each deployment marked same, changed or cannot load (AIO-64; built in AIO-223). The engine side has said that each of releases 0.13.0 to 0.17.0 changes artefact layouts or behaviour, so the node will run that pass at least five times before engine 1.0, and it is worth building early.

## Field evidence, outages and overload

No rule in the library has been proven on a real building, and the service is designed to produce that evidence without claiming it in advance.

### What the product says until then

Three kinds of evidence exist and the interface keeps them apart on every rule: verified (vectors and mutants on one engine version), simulated (29 cards carry sweep records), and field (none yet). A rule’s page shows which it has. The word “verified” always appears with what it covers.

### Collecting field evidence

Every label a person puts on an episode, and every case outcome, is a field record: the rule and its content id, the equipment class, the climate and season, the gate used, real fault or false alarm, the confirmed cause, and whether the repair cleared it. A site can export these records with identifying detail removed. The library’s card format already has a `validation` list for simulation sweeps; a field kind beside it would let confirmed outcomes flow back to the rules. That is the fourth library request. No real building is part of the release plan, so until a site shares its records, the evidence comes from the simulation bench: a simulated plant with injected faults behind simulated BACnet controllers, with the caveat that an injected fault is known in advance in a way a real one is not.

### Outages

The runtime host’s accepted rules apply to fault rules unchanged, and the service turns them into answers.

| Event | Host behaviour | What the service shows |
| --- | --- | --- |
| Input lost | Frame held | Not evaluated, reason input held; open cases stay open and are marked “not being evaluated” |
| Node restart after an orderly stop, no reading missed | Continues from the snapshot of that stop, except after a quick reboot whose next instant falls badly: then it starts fresh (runtime host note, “Gaps”). The eight counter rules start fresh | Not evaluated for the first frame, reason restarted; a daily rule keeps that day’s close under the four conditions in the runtime host note, and hides it otherwise |
| Node restart with a reading missed, or after a crash or a power cut | Fresh start, with an event | Not evaluated, reason restarted, until the rule’s warm-up span has run; for the sampled-counter rules that is up to about two hours, as their cards state |
| One reading missed while running | Fresh start. The two daily rules run the slot as masked and go on | As above; for a daily rule, nothing changes until more than one hour of readings is lost in a day, which hides that day’s close |
| Device replaced | Its points are down, and bindings are suspended until a person confirms or the known device is back | Not evaluated, reason input held; re-tests pause |
| Site model revision undercuts a binding | Rule keeps running, flagged | Cases opened while flagged carry the flag |

An open case never closes because its rule stopped evaluating. Silence is not a repair.

A rule with a long span may seldom finish one. CHW-0002 and HW-0008 need 8 unbroken days, CHW-0003 and HW-0006 need 4, SYS-0009 needs 2 hours 15 minutes. At one missed reading in a thousand, 8 unbroken days at 300 s frames happen only about one time in ten. So the rule’s page and the coverage report show, for each rule and equipment, when the rule was last fully evaluated, and a live rule that has not been for long is counted apart (“The coverage report”). Without that date a rule that never finishes looks like one that found nothing.

### Overload

Under sustained overload the host sheds shadow instances first, then fault rules, never active sequences. Within fault rules, the service gives the host an order: trial deployments first, then live rules by severity from 4 upward, with rules that have an open case shed last. A rule that others name in their `suppressed_by` takes the place of the most severe rule that it can hold back, because without it they would all raise cases. One rule can come before this order: one that overloads a thread by itself, since to pause the others would not help (owner, 2026-12-23; [runtime-host.md](runtime-host.md), “Shedding”). Every shed rule is reported, and the coverage report shows the building as partly unwatched for as long as it lasts: a rule that is shed or parked is not counted as watched while that lasts.

### Size

A school with a dozen air handlers and 200 terminal units, with every applicable rule live, is a few thousand deployments. Answers are stored as intervals, so storage follows changes, not frames. Evidence is the larger cost and is bounded per case. None of this is measured.

## Requests to the library and engine

The design asks four things of the library, nothing new of the engine, and nothing of the drivers. The four are filed in the library’s backlog as OCL-272, OCL-273, OCL-274 and OCL-275, in the order of the table.

### Library

| # | Request | Why the node needs it | Until it lands |
| --- | --- | --- | --- |
| 1 | The host contract of a fault card as data: the precondition gate as declared conditions or an enable input; which outputs are verdicts and which are evaluation gates; whether rule state is held or reset when the gate drops; and which equipment a suppression or cluster relation reaches | Every card puts these in prose, and the node must enforce them on every frame | Suggested gates kept in the node and confirmed by a person; output roles read from card prose by hand |
| 2 | Playbooks and clusters in the data package | The package ships neither, so a node pinned to the library cannot show a playbook or group by cluster without a second copy | A build step reads them from the pinned checkout |
| 3 | Impact estimates in executable form, with declared inputs, vectors and an identity | The 18 direct-measurement formulas are sentences | Cases show hours in fault, episodes and the card’s range |
| 4 | A field kind in the card’s `validation` list, and the record a host should export for it | Confirmed outcomes from sites have no route back to the rules | Field records stay on the node |

Request 1 is the one that matters most, and it is not small: it touches all 137 cards, and an enable input changes content ids. The library’s event-counter decision already lists an enable input as a follow-up, so the request is to scope that follow-up with a host’s needs in view, not to start something new.

Six more were asked of the library on 2026-12-20, none blocking the first fault release. The gate file cites them by these numbers. The library answered on 2026-12-20; its issue and planned release follow each.

1. An in-rule evaluability output for AHU-0017 and AHU-0034 (|OAT − RAT| at least a minimum, as AHU-0006 has). Library #323, library 0.4.0.
2. The operating state classifier program. Library #326, a design note first, not yet planned. The note will say whether the minimum outdoor damper position is an input or a parameter, what a signature that matches no state gives, how thresholds and hysteresis meet the 30 minute delay, and whether it also gives the time since the last change of state.
3. AHU dictionary rows for a ventilation override or demand state (library #325, library 0.5.0) and for freeze protection status (library #357, split off on 2026-12-24, with no release: it waits for a class from ontology #67 that means “freeze protection is active now”, apart from a tripped freeze stat). No release of Kelva waits for either: until a row is pinned, a person picks the site’s point.
4. That the host contract carry the gate refinements of the first gate set: span after the gate opens, steady for, held for, serving unit, known, optional, units. Added to library #290 as a comment, with the HW-0009 and AHU-0022 observations.
5. A VAV row for the zone heating loop output, with VAV-0003’s satisfied band no longer beginning below the heating setpoint. The library fixes the band in the rule (library #324, library 0.4.0); the heating loop output becomes an optional input only if the band alone does not tell warm-up from a stuck valve.
6. With the engine: frames that checked mode refused and the vectors never met (AHU-0006, AHU-0021 and AHU-0030 at equal outdoor and return air, VAV-0004 at a zero flow setpoint). Library #322 guards these, and library v0.3.1 on engine 0.13.0 carries it; engine #1279 then replays every vector in both modes, engine 0.14.0.

Later, from the library lead: AHU-0022 reports only the onset of hunting against its own last two hours (library #327, see “The first set”).

### Engine

Nothing new. The design leans on work already in the engine queue: the nominal frame instants helper and the frame continuity helper (engine #1190, #1239), vectors at irregular recorded times (#1223), published memory figures (#1243), and the binder items already raised. Until the helpers land, the node forms frame time as start plus k times period itself, as the engine side advised.

### Inside Kelva

Follow-up issues to cut once this note is accepted, not before: the suggested gate set for the first rule families; the interface for posting a case’s condition to the alarm service; equipment attributes for capacities in the site model; the history frame source (already AIO-62); the behavioural diff and requalification pass (already AIO-64); and a revision of the thin-slice event (AIO-70) so that it records the three answers and a reason instead of a two-valued result.

## Owner decisions needed

Seven questions, each brought as its own decision card in this order. The table is updated as each is answered.

| # | Question | Recommendation | Status |
| --- | --- | --- | --- |
| 1 | Must a fault rule pass a trial and be made live by a named person before it opens cases? | Yes. Silent run of 7 days and 1,000 evaluated frames by default, set per site; history replay where history allows | Decided 2026-12-19, as recommended |
| 2 | May a rule go live without a recorded gate for its card’s precondition? | No. A gate, or a named person’s waiver with a reason | Decided 2026-12-19, as recommended |
| 3 | What closes a case? | A passing re-test by the same rule. A person may close without one, with a reason, shown as closed unverified | Decided 2026-12-19, as recommended |
| 4 | What may agents do with rules and cases? | Read, annotate, analyse and propose. People make rules live, label, dismiss, snooze and close | Decided 2026-12-19, wider than recommended: agents may also acknowledge, snooze and dismiss cases of severity 3 and 4 under a grant. Widened 2026-12-24 (owner, AIO-157): under a grant they may start a silent run of a rule they wrote |
| 5 | Does a snooze need an end date? | Yes. Default 30 days, ceiling one year; “until released” is a separate right with a review date | Decided 2026-12-19, as recommended |
| 6 | What impact figure may a case show? | A computed figure only from this building’s measurements; otherwise the card’s range labelled as a population estimate, with hours in fault | Decided 2026-12-19, as recommended |
| 7 | How are cases grouped in the first release? | Only by relations the library declares: suppression, adjudication and clusters. No inferred causes | Decided 2026-12-19, as recommended |

## Amendments after the cross-feature reviews

Made on 2026-12-19, in place in the text above, by owner decision (fold the review corrections into the accepted notes). Sources: the data flow review (DF), the gaps review and the loose ends doc. No owner decision of this note was changed.

1. Program revisions are keyed by the program key, the SHA-256 of the CXF source; content id and engine version are attributes of what ran (DF1; AIO-17).
2. Case evidence cites the program key, the binding revision’s bn\_ id, and the site revision number with the model section’s digest (DF2, DF3).
3. Retunes are deployment changes in the control section of the site configuration; snoozes and dismissals are operated fields (DF14; AIO-17).
4. Case events go to the node’s one journal in the same transaction as the case change (DF17, decided; AIO-79).
5. The fault rule periods 150, 180 and 300 s are settled in the runtime host note (AIO-7 amendment).
6. New subsection: site-written and agent-drafted fault rules (gaps review; AIO-178). Their own vectors as well as the trial were decided on 2026-12-19 (loose ends question 3).
7. A fault answer keeps the marks of its frame: not continuous, out of service input. Fault rule inputs take hold only, so no answer rests on a substitute value. An input that its device reports faulty is held (design lead, 2026-12-19; AIO-7, AIO-70).
8. New reason for not evaluated: restarted. A fresh rule does not judge until its warm-up span has run, and each rule shows when it was last fully evaluated (design lead, 2026-12-19; AIO-70, AIO-196).
9. New reason for not evaluated: the engine refused the frame (design lead, 2026-12-19; AIO-69).
10. The requalification pass is the AIO-64 answer: vectors plus the last 24 hours, marked same, changed or cannot load (loose ends; AIO-223).
11. New subsection: how fresh a rule’s inputs must be, checked when a binding is made (design lead, 2026-12-19; AIO-189, AIO-208).

**Amendment after the ontology and library exchange (2026-12-19).** AHU-0027 (stale manual override) runs one instance per critical point. A person confirms the list at commissioning; the node proposes the air handler’s commandable setpoints, enables and outputs. Each instance has its own case, about the point and grouped under its equipment. A point’s override flag is true in any of these cases:

- priority slot 8 is held by another writer, not by the node and not by a field schedule whose Priority\_For\_Writing is 8 (a scheduled value is not a manual override; AIO-818);
- another slot that the site declared at commissioning as used for manual overrides is held;
- the vendor’s operator-override flag is set;
- the node itself holds an Operator or Emergency claim on the point.
- on a point with a virtual priority array, the device holds an outside value: a value that is not one of the node’s values (command-authority.md, “Outside values”; AIO-780, 2026-12-20).

The node’s Demand, Agent, Request, Sequence and Schedule claims never count. Slots 2, 5 and 6 (life safety, critical equipment control, minimum on and off times) are not overrides unless the site declares them. The rule waits for library #309 and fits v0.6 or later. For exchange, the ten case states map onto the shared six (open, acknowledged, re-test, closed, dismissed, snoozed), and verified or unverified is a separate fact on a closed case.

**A change to the manual slot list is a rebinding (2026-12-19, recorded on library #309).** It changes what the input means, so it is never applied to a running instance: each affected point starts a new instance. If an added slot is already occupied, the timer starts at that frame, and earlier time does not count. If a removed slot clears the flag while the override is still there, the open case does not close as verified: it stays open, or a person closes it as unverified with a reason. Where a device supports them, `Value_Source_Array` (per slot) and `Value_Source` (the value in effect) may be shown beside the case as evidence, never used for the flag.

**For every rule, a clear after a binding or commissioning change is not proof of a fix.** Re-test evidence counts only from frames evaluated under the binding and commissioning facts that were in force when the case opened. If those facts change while a case is open, re-test restarts under the new instance, or a person closes the case as unverified with a reason.

**A case belongs to a rule as the library publishes it, not to a physical fault (2026-12-19, after library #209).** Today AHU-0039 covers both directions of supply fan proof (fails to start, runs unbidden) at 15 s each way with one severity, and FPB-0001 and FCU-0006 do the same for their fans at 60 s each way. Library #209 will split all three into a fail-to-start rule (15 s, severity 1) and a fail-to-stop rule (60 s, severity 3). It will publish an old-to-new map that names each replaced rule's successors and what of the old rule each one covers. So:

- **Key.** A case is keyed by the rule's bundle id and the instance's subject: the equipment, or the point for a rule that runs one instance per point, such as AHU-0027. The node never keys a case on a direction or a sub-fault from a rule's diagnostic outputs (`yFailToStart`, `yUnexpectedRun`). It keeps them as evidence. Until the split, one AHU-0039 case on a fan covers both directions, and its evidence shows which flag was true.
- **Severity and timers.** A case's starting severity, its timers and its playbook are read from the card of the program revision that ran. The card is stored beside the revision, and the case names the digest of the card it read, because a library release can correct a card and leave the graph as it is (AIO-282). A site's severity override is a site setting stored against the bundle id (or the equipment), as above.
- **The old rule stays on the node.** A library advance adds revisions. It never removes or stops an admitted revision or a running deployment (sequence deployment note, "Admit" and the record table). Each revision keeps its CXF, card and vectors, so a replaced rule can keep running and be requalified. If an engine advance marks it changed, it goes to trial like any changed fault rule. If it cannot load, it stops. Either way it opens and extends no cases until a person makes it live again, its open cases stay open and say why, and the coverage report shows what it watched as not watched.
- **Nothing it watched goes unwatched by default.** A replaced rule keeps running on that equipment until its live successors there cover everything it watched, by the library's map, and each of them has answered there at least once, or a person records that a part is left unwatched, with a reason. Then it stops there. If the map does not say what a successor covers, the node assumes that no single successor covers everything. While only the fail-to-start successor is live on a fan, the old rule still watches for a fan that runs unbidden. The coverage report shows each part as watched by a successor, watched by the replaced rule, or not watched by a person's choice. For that time one fan can have two open cases, the old rule's and a successor's. That is the price of never leaving a direction unwatched.
- **A successor that keeps the bundle id** is a new revision of the same rule (see "The catalogue"). Its open cases carry on, and a re-test in progress restarts under the new revision, as for a binding change. If the map says the revision no longer covers part of what the old revision watched, the old revision keeps running beside it for that part, as above. A case whose evidence shows a condition the new revision does not cover cannot close as verified under it. A person closes it, unverified, with a reason.
- **A successor with a new bundle id** is a new rule on that equipment. It needs its own binding, gate or waiver, trial and named person before it opens cases (owner decisions 1 and 2).
- **What is offered to a successor.** When a person prepares a successor for a piece of equipment, the node offers what the replaced rule had there. The binding is offered as a hand binding for each input whose name and meaning the map carries over, and the binder's own plan is shown beside it. A binding is never swapped silently. The gate or waiver is offered, because the card's precondition may have changed. Retuned parameters are offered where the map says the parameter carries over (the AHU-0039 card tells belt-drive sites to raise `start_proof_time`). A per-rule severity override is offered for each successor. Nothing is copied without that person accepting it. The trial runs as for any new rule, using history replay where history allows.
- **Closing the replaced rule's cases.** Only a person closes them, under owner decision 3, and they stay open by default. When a step makes the replaced rule stop on a piece of equipment, the node lists that rule's open cases there. The person taking the step picks any to close, each as closed unverified, with that person as the actor and "rule replaced" as the reason. Enabling rules in bulk never closes a case. A case left open stays on the list, marked "rule replaced", until a person closes it. An open case never closes because its rule was replaced, just as it never closes because its rule stopped evaluating. The old case's history stays on it and is linked from the successors' cases, never merged into them. A successor opens its own case on its own first episode.
- **Alarms.** After the split the library has its first severity 1 rules (fail to start). The fail-to-stop rules move to severity 3, so a fail-to-stop case no longer posts an alarm under the default site setting (severity 1 and 2). AHU-0039's unexpected-run direction posts one today at severity 2. A site that wants it posted sets that per rule.

The thin slice drives the fail-to-start direction, whose 15 s does not change with the split. Its tests assert on the frame answer, not on severity or the stop timer, and its event stores `yFailToStart` and `yUnexpectedRun` as values (AIO-70).

**Amendment after the engine lead’s closing hand-off (2026-12-20).** A daily rule restored after an orderly stop, with no slot missed, keeps that day’s close when its own day records were saved with the snapshot, its inputs are read again and the clock is trusted, and the engine version and parameters are those of the snapshot (runtime host note, “Continue or start fresh”). The warm-up span is computed by arrival time, and 13 rules with no time-only figure keep the handling named in the runtime host note, which also names three rules for which this is open (AIO-70, AIO-196, AIO-198).

**Amendment for the first gate set (2026-12-20, AIO-77).** The frame condition language gained the tests false and known, units on numbers, `steady_for_s`, `held_for_s`, a point on the serving unit and optional conditions; every gate must stay open for the rule's warm-up span before an answer counts; a stuck fan status found by AHU-0039 makes the gates on it unmet; a suppressor that cannot answer suppresses, and the span runs again after a suppression; three expected engine refusals raise no event (design lead, after the build lead's review). The suggested gates became one data file for the 41 rules with a complete binding plan, which also records each output's role. The owner decided the first set of nine rules and that the operating state, where the BMS has none, comes from a library program. See “The precondition gate”.

**Amendment after the Open Control reply of 20 December (2026-12-20).** Read against engine `63613db0` and library `37b6f1f4`. The owner held AHU-0022 out of the first set until library #327 fixes it, so the set is eight rules (“The first set”). The checked mode refusals of AHU-0006, AHU-0021 and AHU-0030 stay expected until library #322 is in the pinned library; the library's 0.13.0 release (#310) changes no rule, so they stay expected after that pin advance too. The six library asks have issue numbers (“Requests to the library and engine”). HW-0011, VAV-0005 and VFD-0004 now have a warm-up figure (runtime host note, “Continue or start fresh”).

**Amendment after the Open Control dates reply (2026-12-20).** The library renumbered its releases: 0.4.0 card and rule corrections (#323, #324, #327; about mid-January), 0.5.0 binding confirmation (#309 and #325; about February), 0.6.0 Guideline 36 alignment (the operating state classifier #326 and the structured estimates #292; about March), 0.7.0 the counter redesign (#285), after engine 0.16.0. The divisor guards (#322) may ship earlier, in the pin-only release on engine 0.13.0 (#310, about 23 to 27 December). If they do, the expected refusals above end with that pin advance, in the same pull request; if not, with library 0.4.0. On #309 the library confirmed the split reads as the node needs: a manual override is defined by the claim level that holds the point, so a write at the occupant request level is not one. The dates are the Open Control lead's estimates, not commitments.

**Amendment after library #322 merged (2026-12-20).** The divisor guards merged and ship in the pin-only release on engine 0.13.0, so the expected refusals end in the pull request that advances to it (library v0.3.1; AIO-610). Ten rules are guarded: AHU-0006, AHU-0021, AHU-0030, CHW-0001, ERV-0001, HP-0001, HW-0002, RTU-0005, RTU-0006 and VAV-0004. Each divides by 1 while its own "can judge" output is false. Outputs are unchanged, but each rule's content id, spec id and receipt change, and so do the registry digests, so all ten requalify with the rest of that advance. AHU-0006's scenario `zero_denominator_infinite_fraction_silent` is now `zero_denominator_divide_guard`. A guard is only as safe as its threshold: library #330 (0.4.0) states the floors of the ten "can judge" thresholds and of VAV-0007 to VAV-0009's sigma, and commissioning reads them once it ships. Until then commissioning refuses a zero or negative value for those parameters. Until library #331 (0.4.0) the library's gate replays only in reference mode, so it does not catch a dropped guard; Kelva's checked-mode bench run does for the rules it pins. RTU-0007 still refuses a frame when the host's baseline breaks its point contract; library #329 (0.4.0) makes it report that through a `yBaselineOk` output instead. RTU-0007 is not in the first set.

**Amendment after the freeze protection row was split off (2026-12-24, AIO-77, AIO-699).** Read against the four cards at library `5fafc77c`: none of the rules has a freeze protection input. The note now says what a unit without the point does (“When the unit has no point for an optional condition”), and how the coverage report shows a live rule that gives no answer (“The coverage report”). The gate file’s fact `freeze-protection-rare` is replaced by `no-freeze-protection`, and a unit that has freeze protection without a point needs a waiver of that condition. The fact `no-ventilation-override` no longer covers a unit that has an override. A choice has no end date, and a live rule stays live when it is changed.

## What was and was not verified

Read in the repositories on 2026-12-19, nothing run. The first gate set (2026-12-20) adds one run, made outside this note: a prototype of the bench plant replayed the nine first-set rules through the engine’s replay, recorded on AIO 77.

- **Counted by script** from the library at `15707e3`: 137 cards and their front matter fields; clock steps in the 137 vector files; block classes in the rule graphs; the 30 rules whose every input is marked confirmed, which matches the engine side’s figure.
- **Read**: the library’s bundle contract, its event-counter design note, three cards in full, one playbook, the cluster file; the engine’s host responsibilities page and the design notes for replay, commissioning, trend gaps and diff; the Kelva scaffold and its pin check.
- **Taken from others, not recounted**: 22 rules with an eligible binder plan and 203 refused input uses (engine side); the accepted notes for the runtime host, driver binding, site model, command authority and sequence deployment, from their summaries and the passages quoted here.

Not checked, and stated as open:

- Whether each of the 84 rules with extra outputs uses them as gates or as sub-verdicts. The split was not counted; the card prose would have to be read rule by rule.
- Whether a rule verified at 300 seconds behaves the same at a faster tick. The design avoids the question by running each rule at its verified tick.
- How many of the 137 preconditions reduce to a frame condition on one point, and how many need an installation fact. The gate design assumes most do; that is a judgement from a sample of cards.
- The size of evidence per case, replay speed on node hardware, and the cost of a few thousand deployments. All unmeasured.
- The re-test lengths, the 30 day recurrence window and the trial defaults. They are proposals with no data behind them.
- The alarms note (AIO-10) is being written in parallel. The boundary here is agreed between the two drafts and neither is accepted yet.

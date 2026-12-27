# Design note: the agent tool set (AIO-932)

Status: written by the design lead on 2026-12-21, on the owner's go-ahead for one design pass. Design
only: nothing here is built. Three things in it are the owner's own answers of that day: Stop agents
withdraws agents' open proposals, the read-only token marked as an agent's before v0.11, and an agent
with the right may add a device and enable a point (AIO-894). Two more are the owner's of 2026-12-24: shadow
runs of an agent's own drafts, and a notice for the person it works for (AIO-157). The rest is
the design lead's, and every number is a first guess. It completes the first tool set of the
[API and agent interface note](api-agent-interface.md) (AIO-18) and the tool rules of the
[agent experience note](agent-experience.md) (AIO-569), whose five owner answers stand.

## Summary

The accepted notes promise agents more than the first tool set can carry. Diagnostics, schedules,
settings, logs, energy, reports and notes on alarms and cases have no tool. An agent can watch points
but not the answer to its own proposal, and it is told to renew a lease with no call that does so. This
note closes the list.

| Topic | Rule |
| --- | --- |
| Tools | The first set and the ones this note adds. Every agent promise in a note maps to one of them, or to "not for agents". |
| Changes | One road: `kelva_plan` and `kelva_commit` carry every change an agent may make itself, `kelva_propose` every change a person must make. A short closed list of writes needs no plan. No tool per kind of change. |
| Watching | `kelva_watch` also covers alarms, cases, deployments, device health, and the agent's own claims, proposals and jobs. |
| Leases | `kelva_renew` extends the agent's own claims, changes no value, costs no write budget and leaves a record before it answers. |
| Proposals | At most 10 open per agent, one per act and target, each with an expiry and an answer the agent can read. |
| Long work | One job record with progress, cancel, result and expiry, for people and agents. |

## Decisions this note respects

| Decision | Where |
| --- | --- |
| No operation is agent-only; every tool wraps catalog operations that HTTP callers have | [agent-experience.md](agent-experience.md), check P1 |
| Few tools that compose; targets are ids; plan is the only road to a change; a call that returns untrusted text cannot also write | [api-agent-interface.md](api-agent-interface.md), "Rules for tools" |
| What each agent may hold, and what it never holds | The rights register of [settings-and-rights.md](settings-and-rights.md), agent column |
| Surveys and captures need a person | [troubleshooting-toolbox.md](troubleshooting-toolbox.md), question 2 |
| An agent may publish label and additive changes where it holds Publish | [configuration-identity.md](configuration-identity.md), question 3 |
| No agent places, cancels or ends an occupant request | [api-agent-interface.md](api-agent-interface.md), "Operations and callers" |
| A schedule proposal is a draft revision of the schedule that a person saves; it never moves the site revision | [schedules-calendars.md](schedules-calendars.md), "AI off and AI on" |
| A lease is at most 60 minutes, and the node releases the point when it runs out | [command-authority.md](command-authority.md), "Leases" |
| Jobs end at a deadline and are never restarted by the node | [supervision-recovery.md](supervision-recovery.md) |

## The tools added

The first 19 stay as [api-agent-interface.md](api-agent-interface.md) lists them. A level is the lowest
that sees the tool; the grant decides the rest. Each tool reaches `/mcp` at v0.11 Agents if its
operation exists by then, and with its operation otherwise.

| Tool | Purpose | Level | From |
| --- | --- | --- | --- |
| `kelva_my_work` | This agent's own open items: claims with the lease left, proposals with their state, remarks, look-agains, jobs, one-off schedule changes; one item in full by id, a job's result included | 1 | This note |
| `kelva_explain_point` | The point trace: each step from device to sample, and where it stops | 1 | Toolbox |
| `kelva_health` | Counters, states and health events for the site, a network, a device or a point | 1 | Toolbox |
| `kelva_exchanges` | Exchange log records, or a capture's counts by service, outcome and device; never raw frames | 1 | Toolbox |
| `kelva_run_diagnostic` | List a device's or network's tools with class and cost, or run a passive tool or a probe by name | 1 passive, 3 probe | Toolbox |
| `kelva_schedules` | Schedules, calendars, the preview, the timeline and drift | 1 | Schedules |
| `kelva_energy` | The energy ledger and emissions; the demand state, events and event reports; after v0.12, savings studies with their state, range and reasons | 1 | Metering, demand response |
| `kelva_reports` | Any report by kind and period: alarm metrics, the handover sheet, the site summary, coverage, commissioning readiness, issued findings reports and the preview of one and, after v0.12, the savings report. Each through its one read operation, inside the agent's scope and its sponsor's, with the sponsor's company where a report is filtered by company (AIO-984), never the stored document of a closed month. A findings report is not filtered: it is read whole or refused, with the logo’s digest and never its bytes | 1 | Workspace, alarm handling |
| `kelva_model` | A draft and its plan, revisions and their difference, drift from files, the applicability table; a bounded SPARQL query where the graph path is on | 1 | Site model, configuration |
| `kelva_settings` | List and explain settings | 1 | Settings |
| `kelva_logs` | The node log with Read logs; the audit trail with Read audit | 1 | Logging |
| `kelva_replay` | Start a replay of a rule, program or draft over a window of history, as a job | 1, with Run replay | Histories, graph views |
| `kelva_note` | Add words, marked as the agent's: a note or analysis on an occurrence, a case or a comfort call, a commissioning finding it opens or a note on one, a draft work item, a handover or brief paragraph, a remark for the operator or a look-again ("Limits on notes") | 2 | Alarm handling, fault detection |
| `kelva_cancel` | Withdraw this agent's own open proposal, remark or look-again, or cancel its own job | 1 | This note |
| `kelva_renew` | Extend the leases of this agent's own claims | 3 | Command authority |
| `kelva_draft_program` | Submit authoring text and vectors for a sequence or a fault rule, and get the admission findings | 4 | Sequence deployment, fault detection |

Four promises land in tools that exist:

- `kelva_alarms` also reads routes, rotas, who is on call, receipts and the notification timeline,
  never contact details.
- `kelva_deployments` also reads live logic values, a case's logic snapshot and point lineage, with
  the Read logic right.
- `kelva_draft_model` also drafts new networks, devices and points, and enabling a point, which an agent
  may publish itself under "Publishing", and settings changes, which a person publishes. It never holds an
  allow-list entry or limit, a level table row or a schedule edit.
- The toolbox's `kelva_capture_summary` folds into `kelva_exchanges`: a capture is a stored set of
  exchanges.

A probe is level 3 because it puts traffic on the field network, which matches the Network doctor's
ceiling. It is charged to the agent's account inside the diagnose share. Another agent's note or remark and the
findings of `kelva_draft_program` come back in the untrusted envelope, like text from a device.

**The list stays readable.** An agent sees only the tools its level and grants open, so an Observe agent
sees at most 27, and a role's allow list narrows that further. The gate fails when the full list, with
its schemas, passes 64 kB (a first guess, to tune at the first agent trial).

## One road for every change

`kelva_plan`, `kelva_propose` and `kelva_commit` take a **kind** of change. The kinds come from the
catalog: each change operation gains one field, **agent road**, which is `commit`, `propose`, `direct`
or `none`. The plan's schema is one closed choice over the kinds the caller may use, each with its own
strict fields. A new change operation without the field does not build.

### Effect classes

The catalog's effect class decides who may call an operation before any grant is read, so each class
has one meaning.

| Class | Meaning | Examples |
| --- | --- | --- |
| Read | Alters nothing, sends nothing to the field and starts no job | A list, the point trace, a passive tool, a watch |
| Plan | Computes or keeps something for the caller alone, and nobody else relies on it | A dry run, a replay, cancelling one's own job |
| Change | Alters equipment or a record others rely on, or puts traffic on the field network | A command, a release, a renewal, a proposal, a note, a draft, a probe |
| Administer | Access, the allow list, the level table, the node itself | Never an agent |

### Writes that need no plan

Rule 7 of AIO-18, plan is the only road to a change, holds for the `commit` and `propose` roads. The
`direct` road is this closed list. The gate holds it: an operation joins only by a change to the list.

| Tool | Why no plan |
| --- | --- |
| `kelva_release` | Lowering authority is never made to wait |
| `kelva_renew` | No new value; it is judged like a write ("Renewing a lease") |
| `kelva_propose` | The plan token it carries is the plan. It adds a row to the inbox and touches nothing else |
| `kelva_cancel` | It only takes back the agent's own proposal, remark, look-again or job. A proposal is a record others rely on, so withdrawing one is of the change class; a job is of the plan class |
| `kelva_note` | Words marked as the agent's, inside their own limits. A finding it opens is one: it stops no sign-off until a person says so |
| `kelva_draft_model`, `kelva_draft_program` | A draft runs nowhere until it is planned and published, or promoted |
| `kelva_run_diagnostic`, for a probe | It writes no property; it has its own class, cost and share |

`kelva_replay` is of the plan class, so the rule does not touch it.

### The roads

| Agent road | Kinds |
| --- | --- |
| Commit (level 3, inside its grant) | A command at the Agent level, a tuning input included; a named action whose own definition says `commit`; a one-off schedule change inside the schedule's agent limits; none of these when it would move a point that is closed to agents ([command-authority.md](command-authority.md), "Points that agents keep off"); acknowledge, snooze or dismiss a case of severity 3 or 4 that holds no posted alarm. At level 4 only: publish a draft of its own ("Publishing"), and start or end a shadow run of its own draft ("Shadow runs of its own drafts") |
| Propose (level 2) | Everything in the row above; a named action whose definition says `propose`; an override with an end date; an acknowledgement of one to 50 alarms, none of them Critical, a shelf, out of service, an upstream link, attaching an alarm to a case; an alarm rule or limit edit; a meter's high-use limit; after v0.12, a savings study or an adjustment to one; a schedule, calendar or following edit; an operated setting; a route, rota or subscription; enabling a fault rule, or a set of them, and a retune; a snooze or dismissal of a case of severity 1 or 2; a sequence promotion with its evidence; an opt out, a shed or a demand policy change; a survey, capture or scan plan; a recording or retention policy, an invalid span, an import mapping; a configured value; a handover of equipment from the BMS; publishing a draft it wrote, of any class it may draft |
| Direct | The list in "Writes that need no plan" |
| None | The table "Not for agents" |

- **What an approver does.** The approver needs the right the operation itself needs. Approval plans
  again, shows the fresh plan and performs the act as that person, as AIO-18 settles.
- **A proposed edit of configured fields** holds the edit and the revision it was read from. Approval
  publishes it in the approver's name after the fresh plan. An approver who may edit drafts but not
  publish gets it as a draft of their own.
- **A proposed schedule edit** is a draft revision of the schedule with the agent's reasons. It does
  nothing until a person with the schedule right saves it. It is never part of a site draft and never
  moves the site revision ([schedules-calendars.md](schedules-calendars.md)).
- **Proposed facts are not proposals.** Classes, relations and bindings go into a draft with
  `kelva_draft_model` and wait in the classification review ([site-model.md](site-model.md)).
- **A handover of equipment from the BMS** may be proposed ([bms-coexistence.md](bms-coexistence.md)) and
  is never committed by an agent. The approver holds Administer access and signs in afresh, because
  the automation owner is a fact of the allow list ([bms-coexistence.md](bms-coexistence.md); AIO-907).

### Named actions

The road stands on each action's definition, never on `actions.commit`, and an action whose definition
does not name one has `none`. The gate refuses a definition whose road breaks this table.

| What the action does | Its road |
| --- | --- |
| It is a stop switch, a commissioning test write, or an occupant request of any type | `none` |
| Every effect is a claim at the Agent level with a lease, inside the grant's limits, or the release of the calling agent's own claims | `commit` at most |
| It would release, shorten or overwrite a claim of another writer, or claim at any other level. "Release every override on this air handler" is one | `propose` at most |
| It has no effect on a claim | The road its act has in "The roads", and `none` if the act is not listed there. Acknowledge, shelve and out of service are `propose` |

An action that fits two rows takes the stricter road. "At most" means its definition may be stricter
still, from `commit` to `propose` to `none`. The effects are checked again at the commit against the
claims then in force. An action that would now reach another writer's claim is refused.

### Publishing

An agent publishes only when all of these hold. The owner's answer of 2026-12-19 allows label and
additive changes; the level and the own-draft rule are the design lead's. The one other thing it publishes is
a shadow run, under rules of its own ("Shadow runs of its own drafts").

- It is at level 4, holds Publish over everything the draft touches, and the site's agent publishing
  setting is on.
- Every change in the draft was written by that agent. One row written by a person or by another agent
  makes it a person's to publish.
- Every change is of the label or the additive class, as the publish step works it out from the rows.

The additive class is whole for an agent: a new network, device or point, and enabling a point (owner,
2026-12-21, AIO-894). So an agent with the right may accept a discovered device and start field traffic
to it. What bounds that:

- A new network, a new device or a point on no equipment is in no building and no class yet, so it needs
  a Publish grant over the whole site, for the agent and for its sponsor if it has one.
- The publish plan shows each changed network's request rate and is refused above its budget, as for a
  person ([driver-model.md](driver-model.md)).
- An enabled point is read only. Commanding it still needs the allow list and a test write, both a
  person's.
- A Modbus point whose multiplier stands in a register is enabled with its accepted multiplier empty,
  and stays bad until a person accepts one. A draft that sets or changes that value, also on a new
  point, is a person's to publish ([driver-binding.md](driver-binding.md), "Modbus"; design lead,
  2026-12-23).
- Starting the scan that finds a device, and accepting a class or a site type, stay with people. To make a type and to
  put one on a unit or a point are both such facts, so a draft that holds one is never an agent's to publish, though
  the row is of the label class. A site's own word for a class is set by a person.

A company record, and which company a person or an agent belongs to, decide what a reader sees. They are
of the authority class, so an agent never publishes them (AIO-984).

### Shadow runs of its own drafts

Decided by the owner on 2026-12-24 (AIO-157): an agent may start a shadow run of a rule or routine that it
wrote, when a person has granted it, within a limit on runs at once. For a fault rule the shadow run is
the silent part of its trial. It commands nothing and raises no alarm. Making a rule live and promoting a routine
stay with people. The rest of this section is the design lead's, and its numbers are first guesses.

An **agent run** is a shadow run that an agent started, until it ends or a person takes it over, makes it live or
promotes it. From that publish on it is an ordinary deployment. A run that a person starts from an agent's
proposal is that person's, and never an agent run. Of the rules below, two go on holding for the first and
hold for the second too: "A point that no person confirmed", and, toward agents, "Who sees it".

- **The right.** Shadow own draft, held only under a grant and at level 4
  ([settings-and-rights.md](settings-and-rights.md)). An Administrator may grant it, though no person holds
  it, and must hold Fault work and Publish at every place of that grant. For it, the check on the sponsor
  asks for the right to start the run as a person: Fault work for a rule, Publish for a routine, at that
  place. A standalone agent may hold it. Start and end are operations of their own, outside Fault work.
- **The site's switch.** With agent publishing off, no agent run starts. Where the site asks that the
  publisher is not the author, the start is a proposal.
- **The road.** Start and end are kinds of change on the commit road, so `kelva_plan` comes first. The plan
  shows the binding, what the run adds to memory and load, and the request rate of each network whose
  polling it raises. Above a network's budget it is refused, as every publish is
  ([driver-model.md](driver-model.md)).
- **What it may start.** One program revision on one piece of equipment, or on one point for a rule that
  runs per point. The agent wrote every row of the draft. It holds the program, its binding, its tuned
  values and the deployment in shadow, and nothing else: no fact, gate, waiver, limit or setting. The
  node publishes it as a site revision that names the agent. A library rule, or a set of rules, is not
  its own draft, so it proposes those as before.
- **What must hold first.** The program is admitted, its own vectors pass, the host's admission limits
  have room, and a fault rule has the gate, installation facts or waiver that a person recorded. Where one is
  missing, the plan says which. The agent then proposes the start, and the person who takes it up records
  what is missing.
- **It reads only what the agent may read.** The agent and its sponsor must both be able to read every
  point that the run names, by whomever it was chosen. This is checked at the plan and at the commit.
- **Who sees it.** The values, trends and report of the run, also after its end, are only for whoever may
  read every point that it names. An agent or a sponsor who loses that sees no more of them. Every list,
  report and journal entry says which agent started the run and for whom.
- **A point that no person confirmed.** Where the binder refuses an input, or for a routine's output,
  the agent may name the point itself. The checks of kind, unit and range apply. The run and its report
  carry the mark "point named by the agent". It is not made live or promoted until a person with Fault work, or
  Publish for a routine, has confirmed each such point. The confirmation is a record beside the binding
  revision, with name and date. It makes no new revision, so the days already run count. It is taken back
  by a second record. Whoever takes it back needs the right to confirm it, and chooses hold or run for an
  active routine in the same step. A deployment that is live or active by then is flagged "needs rebinding".
- **No alarm and no case.** An agent run posts no condition and opens no finding. Parking, shedding and
  divergence stand in its report. Its trial cases notify nobody.
- **Limits.** 2 agent runs at once for each agent, 4 for all agents on the node (a setting, 0 to 20; 0
  turns them off), and 5 starts in any 24 hours for each agent. Beyond a limit the plan and the commit are
  refused with `shadow_limit`. The commit checks them in the transaction that publishes the start.

What happens to an agent run from its start to its end:

| Step | What holds |
| --- | --- |
| Start | The end date is published with it: 14 days by default, 30 at most, and never more than the days that its program has left |
| Days in all | The agent runs of one program (`pg_`) on one piece of equipment, or one point, last 30 days together, whatever the revision. After that none starts, until a person who may extend a run has marked a report of them as read or has extended one. Then the count begins again. A program that the agent writes anew has days of its own, and the limit on runs at once still bounds the load |
| New version | A start of another revision of the same program on the same equipment ends the agent run before it in the same publish. A run that a person took over, a live rule, an active routine and one in its soak period stay as they are, and the new run goes beside them |
| Extension | Only a person with Fault work, or Publish for a routine: a new end date at most 30 days ahead. It stays an agent run |
| Taking over, making live, promoting | Each removes the end date in the same publish, by a person with the right for it. From then on the deployment posts conditions like any other, no longer counts toward the limits, and neither the agent nor the Stop agents sheet can end it. Only a run that is still going can be made live or promoted, so the agent proposes that before the end date. The proposal does not extend the run, and closes when the run ends. If the end date and a promotion meet, one of them wins: a retirement is stored only while the head still holds that end date, and once it is stored, extending, resuming, taking over, making live and promoting are refused. It starts again only as a new deployment |
| Ending by hand | The agent ends only its own agent runs. A person with Fault work, or Publish for a routine, ends any. Whoever may trip Stop agents ends them on that sheet: that right publishes this one change and nothing else, and a run that was taken over in the meantime is left alone and named |
| The end date | The deployment is retired and its report is kept, also when the run is parked, shed or held. It needs no publish of its own and is journaled. An end that passes while the node is off counts at the next start, before the run is loaded. A start reads the stored retirements first, so a run that was retired is not loaded again, whatever the head shows and also with no trusted clock. With no trusted clock the run goes on and says so until the clock is trusted |
| A right goes | A grant that ends or shrinks, a sponsor who is disabled or loses the right, a disabled, suspended or expired agent, agent publishing switched off, AI off for the site: nothing new starts, a new version included. Runs that are going stay until their end date, since they command nothing and a stop would throw away days of evidence |
| Stop agents, Stop automation | The same. The sheet shows the count of agent runs and the request rate that they add. After the reset nothing starts by itself |
| Rollback | It never brings back an agent run that ended, or an end date that a person's act removed. The deployment is then an ordinary shadow run |
| Restore | A run comes back with the end date that the bundle holds. One that has passed is retired at the start |

An agent run moves nothing, so its start and its end close no point that is open to agents.

### A notice for the person it works for

Decided by the owner on 2026-12-24 (AIO-157): an agent may turn on a notification for the person it works
for, without asking each time, when that person has allowed it. It never mutes one and never signs up
others. The rest of this section is the design lead's.

- **Who.** Only the sponsor of a sponsored agent, Front desk included. A standalone agent works for no one
  person, so it goes on proposing.
- **The permission** is a personal preference, off by default: "Let my assistant add notices for me". Only
  the person sets it, for themselves, and it covers every agent that they sponsor. An Administrator may turn
  it off for them, never on. No agent may propose it. A restore brings it back off, and keeps what the
  person had undone.
- **The road stays propose.** The agent sends `kelva_propose` for the subscription, with its reason and
  how often the notice would have come in the last 30 days, a figure that the node works out. The node
  checks it like any proposal and then accepts it at once, on the person's standing permission. So level
  2 is enough, there is no new tool, and the record names the agent, the person and the permission.
- **What it may add.** A subscription that the person could add for themselves, from off to on, in
  their digest and never at once. Not a security notice and not the monthly site summary. Turning one
  off, moving one to another channel or from the digest to at once stays an ordinary proposal.
- **It is seen and undone.** The person's next visit and next digest say what was added and why, with an
  undo. The list marks it as added by the agent. After an undo the agent may propose that notice again but
  never add it, until the person turns it on themselves.
- **Limit.** 3 additions in any 7 days for each person. The next one waits as an ordinary proposal. These
  days, and the 24 hours for shadow runs, run on the clock that proposals use ("Limits on proposals").
- **After a stop.** What was added stays, since it is the person's own list. Nothing is added while agents
  are stopped.

### Not for agents

No tool exists for these, and the decision function refuses them on any door, to an agent and to a
token marked as an agent's.

| Act | Instead |
| --- | --- |
| Trip or reset a stop switch; use the Emergency level; take over another writer's value | None |
| Submit, cancel or end an occupant request of any type | None, and no proposal ([api-agent-interface.md](api-agent-interface.md), "Operations and callers") |
| Log, resolve or open again a comfort call, or read its caller text or occupant reference | A note on the call ([occupant-services.md](occupant-services.md), "Rights") |
| Change the allow list or a limit in it, open a point to agents, or change the level table | None, and no draft, except a handover of equipment from the BMS, which it may propose. It may say in a note or a reply which limits the site model and the library card suggest |
| Acknowledge, shelve, take out of service, own or pass an alarm; send, mute or pause a notification | Propose, where the table above lists it. A subscription for the person it works for may be accepted at once ("A notice for the person it works for") |
| Set or change the security contact; turn security notices off for anyone | None, and no proposal ([notifications-escalation.md](notifications-escalation.md), “Security notices”) |
| Accept a fact | Draft the facts; they wait in the classification review |
| Start a library rule, a rule somebody else wrote, or a set of rules in trial | Propose the choice, with reasons; the approver starts a fresh preview. Its own draft: "Shadow runs of its own drafts" |
| Issue a findings report | Run the preview, for a person to read and issue |
| Import a file pack’s fault rule choices | Read the import’s preview and propose the set |
| Promote; make a rule live; publish anything that "Publishing" and "Shadow runs of its own drafts" do not allow | Propose |
| Approve any proposal, its own or another's | None |
| Close a case, label an episode, change a severity; record a gate, an installation fact or a waiver; pause or retire a rule | Note on the case. It may end a silent run that is still its own ("Shadow runs of its own drafts") |
| A test write, an observation, a sensor check, a commissioning run, the "in commissioning" mark, a sign-off | Draft the script or the text |
| Claim, verify, accept, put off or open again a commissioning finding, or say that it stops sign-off; review a trend; change the test plan | Open a finding, or a note on one |
| Accept, confirm or publish a unit value; accept a clause of the written sequence; answer a check on a drawing; keep or retire a test from a replay; save or import a pattern | Draft the value with `kelva_draft_model`, the clause or the vectors with `kelva_draft_program` |
| Start, confirm, go on with, resume or stop a roll out, or put the earlier revision back | None, and no proposal of a list of units. It may read one, and propose the promotion of one deployment |
| Start a survey or a capture; any device action; an engineering write | Propose the survey or capture; nothing for the rest |
| Add, replace or remove an attached file, or read its bytes | None, and no proposal. `kelva_find` lists the files on equipment, points and floor plans and `kelva_reports` those on commissioning records: kind, title, state, time and the role of who added each, never the name ([file-store.md](file-store.md)) |
| Change a setting | Draft or propose |
| Agents, people, grants, tokens, webhooks, secrets, certificates | None |
| Update, backup, restore, the support bundle, restarting or parking a part | Say so in a note |
| Read a tenant, a tenancy, a meter share or an after-hours use record, or change one | None, and no proposal. `kelva_model`, `kelva_schedules` and `kelva_reports` leave them out ([site-model.md](site-model.md), "Tenants") |
| Seal or revise an energy month, choose a factor set | Propose meter facts in a draft |
| Create, lock, adjust, revise or end a savings study, blank its words, import or withdraw a utility file or bill, or accept a join (after v0.12) | Read a study; propose a study or an adjustment ([energy-baselines.md](energy-baselines.md)) |

## Watching

`kelva_watch` takes one or more topics, one selection for each, and a cursor. The topics and their event
shapes are the event stream's, so both doors tell the same story.

| Topic | Selection | What arrives |
| --- | --- | --- |
| Points | Ids or a filter that resolves to at most 500 points | The latest sample per point; older ones are coalesced |
| Alarms, cases | At most 500 ids, or one filter, equipment included | Raised, changed, ended; opened, re-tested, closed |
| Deployments, device health | At most 500 ids, or one filter: equipment, networks or devices | A change of mode or state |
| Own claims | None: always the caller's | Shadowed, released, expired, lost, with the cause |
| Own proposals | None: always the caller's | Approved, changed and approved, rejected, expired, closed with its subject, replaced, withdrawn by the agent, withdrawn by a stop |
| Own remarks and look-agains | None: always the caller's. The watching agent also gets every look-again that is due | Put away, with useful or not useful; due, removed by a person |
| Own jobs | None: always the caller's | Progress at most every 5 seconds; done, failed, cancelled |

- A call waits at most 30 seconds and returns at most 200 changes, then a cursor. Only samples are
  coalesced. Events never are, and never dropped in silence: when the journal no longer holds what was
  missed, the answer says `reset` and gives the present state, paged at 200 rows with a cursor.
- **A person's answer comes back.** A rejection or a change carries the reason the person typed, as
  untrusted text, and the role that decided. It never carries the person's name.
- Rights are checked at every call, for every row. A subject the agent may no longer read ends with
  `no_longer_visible`.
- Alarm text and names arrive in the untrusted envelope. A watch never writes.

## Renewing a lease

`kelva_renew` wraps `commands.renew`: 1 to 50 of the caller's own live claim ids, and a lease length no
longer than the grant's ceiling.

1. **No value.** A renewal repeats the claim's value. A new value needs a plan.
2. **The same decision.** Each claim is judged as if it were written now, by every check of steps 2 to 4
   of the write path in [command-authority.md](command-authority.md), the write budget aside: the grant and its sponsor, the
   allow list, the point's opening to agents, the qualification, a confirmation of the device that a person owes, who owns the equipment, the stop switches,
   the clock profile on a virtual machine, and the limits against the sequence's present value. A
   refused renewal names the rule and leaves the claim to end at its present lease.
3. **The end only moves later**, to now plus the lease. A shorter length changes nothing. A repeat is
   harmless, so the call takes no idempotency key.
4. **A record first.** A later end raises authority, so it needs a durable record before it holds
   ([command-authority.md](command-authority.md), "Safety asymmetry"). Each call writes one journal entry
   that covers its claims: for each, the old end and the new one, or the rule that refused it. The entry
   and the new ends commit together, before the call answers. If storage fails, the whole renewal is
   refused and every claim keeps its present end.
5. **Cost.** One call from the call budget, and no write budget, because nothing is sent to the device.
6. **Each claim gets its own answer.** A claim that has ended returns `claim_ended` with its cause, and
   is never placed again by a renewal.
7. **Renew at half the lease.** Under load a renewal is shed like any other call, and only a release is
   exempt. An agent that renews at half its lease has time to try again; one that cannot loses the
   point to the level beneath, which is the safe side.

A person's override has an end date, not a lease. It is extended by a new plan.

## Limits on proposals

| Limit | First value | On breach |
| --- | --- | --- |
| Open proposals per agent | 10 (setting, 1 to 50) | `proposal_limit`, with the ids of its open ones |
| Open proposals per node, all authors | 200 | `proposal_limit`; people keep 50 of the 200 |
| Same agent, same act, same target | One open | `proposal_duplicate`, naming the open one. To change it, send the new plan with `replaces`, which must name the caller's own open proposal for the same act and target; the old one closes as replaced |
| The same act, target and value after a rejection | 24 hours | `proposal_rejected`, with the person's reason. A different value, or a new occurrence, is a new proposal |
| Lifetime of a proposed act on equipment, an alarm or a case | 24 hours (setting, 1 to 24 hours) | It closes as expired |
| Lifetime of a proposed edit | 7 days (setting, 1 to 7 days) | It closes as expired |

- For all three settings a lower number is the safer side.
- **Which clock.** Lifetimes and the 24-hour wait run as leases do ([command-authority.md](command-authority.md),
  "Which clock a lease runs on"): on the boot clock within a run, and after a restart by the stored
  wall-clock end once the clock is trusted. Where the node cannot tell, it takes the safe side: a
  proposed act closes as expired, a proposed edit cannot be approved until the clock is trusted, and
  the wait after a rejection counts as still running.
- A proposal about an alarm or a case also closes when its subject closes.
- Two agents may propose the same act. The inbox shows them as one row with both reasons, and approving
  one closes the other as replaced.
- An agent proposal never sends its own notification. It reaches people through the inbox, the Now page and
  their subscriptions. The node may send a message about one that runs out before its person next looks, by
  the rules of [assistant-and-operator.md](assistant-and-operator.md).
- The numbers are first guesses, tuned on the bench with the alarm flood scenario.

## Limits on notes

`kelva_note` needs no plan, so its limits are its own. All are first guesses.

| Limit | Value |
| --- | --- |
| Length | 2,000 characters |
| Commissioning findings | An agent has at most 10 open on a node that no person has touched since, each with a title of 120 characters. They need the Commissioning findings right under its grant ([engineering-workflows.md](engineering-workflows.md)) |
| Notes per occurrence, case, comfort call or finding | One an hour for each agent, unless a person asks for more ([alarm-handling.md](alarm-handling.md), "Bounds") |
| Remarks and look-agains | 10 open of each for an agent, and 30 on the node, of which 10 are kept for the watching agent; in any 24 hours 20 new remarks, 60 changes to them, each line once in 10 minutes, and 40 new look-agains; withdrawing is never refused; one line for each agent in the remark on one cause ([assistant-and-operator.md](assistant-and-operator.md)). Refused with `remark_limit` or `look_again_limit`, and about something a person has put away with `remark_closed` |
| Handover sheet or a brief | One paragraph from each agent on each sheet; its newer one replaces it until a person accepts the sheet |
| Draft work items | They count toward the agent's 10 open proposals, and nothing is sent until a person sends it |

A note is marked as the agent's wherever it is shown, and reads as untrusted text to every other agent.
Beyond a limit the call is refused with `note_limit`.

## Long work is a job

An operation that may outlast its call is marked **job** in the catalog, and always answers with a job.
Surveys, captures, replays, trials over history, history exports and fetching a span back from the archive
are jobs, for people and agents.

| Field | Rule |
| --- | --- |
| Id | `jb_`, minted, in the prefix register. A commissioning job is another record (`cj_`) |
| Home | The node store, in `kelva-base`, a table beside the journal that every service above it can use. Kind: ledger record, its start and its end journaled |
| State | Queued, running, done, failed, cancelled. Failed carries a code |
| Progress | Done and total in a named unit, or "unknown". Never a guessed percentage. Held in memory, not stored |
| Deadline | Set per kind. At the deadline the job ends as failed with `deadline` |
| Result | A page through the job's own read, or a file's digest; kept 24 hours, then `result_expired`. A replay run on a canvas keeps its trace in memory for less ([graph-views.md](graph-views.md), “Replay and sandbox forcing”) |
| Cost | The estimate at the start, and the real figure at the end |
| Owner | The caller. Others see it with the right to read its subject |

- `jobs.read`, `jobs.list` and `jobs.cancel` are ordinary operations, and jobs are a topic on the event
  stream. The workspace uses the same record for its progress bars.
- An agent has at most 2 jobs open. Another is refused with `job_limit`.
- Cancel is honoured at the job's next step and always allowed to its owner. A person with the right to
  start that kind may cancel anyone's. Cancelling a finished job whose result is still held, such as a
  canvas replay, drops the result at once.
- A restart ends every job as failed with `node_restarted`, and the caller starts it again if it still
  wants it. Fetching from the archive is the exception: it goes on from the last part on disk, and its
  deadline is worked out from its size ([histories.md](histories.md)). Stop agents, a suspension or a disabled agent cancels that agent's jobs.
- The protocol's own tasks extension stays unused in v0.11 (AIO-569). If it is taken up later it wraps
  this record.

## Suspension

[api-agent-interface.md](api-agent-interface.md) ("What an agent is") and
[command-authority.md](command-authority.md) ("An agent that misbehaves") suspend an agent for repeated
refusals, and did not say which refusals. The rule: a refusal counts toward the threshold when
the agent asked for something it may not have, and does not when the agent did as it was told or could
not have known.

| Counts | Does not count |
| --- | --- |
| A refusal by the decision function for a missing right, scope, level, shipped forbid or bound | A call-rate answer; a limit on proposals, notes, remarks, look-agains or jobs; `remark_closed`, `no_watching_agent` and `not_readable_by_watching_agent`; a call shed under load |
| A write budget breach | `shadow_limit`, `state_moved`, `claim_ended`, `no_longer_visible` |
| | `proposal_duplicate`, `proposal_rejected` |
| | Any refused renewal: the claim ends by itself, which is the safe side |

A token marked as an agent's has no agent record to suspend. Its refusals show beside it in the token
list, where an administrator revokes it.

## Stop agents and open proposals

Decided by the owner on 2026-12-21: tripping Stop agents withdraws every open proposal an agent made.

- It happens in the same act as the release of agent claims, and Stop automation does it too, since it
  stops agents as well. The confirmation sheet shows their count with its other counts, and the list
  behind it ([operator-workspace.md](operator-workspace.md)).
- An approval committed before the stop stands. One that arrives after it is refused with
  `proposal_withdrawn`.
- The switch lives in the command ledger and proposals do not, so an approval compares the proposal with
  the last trip in the ledger. An agent's proposal made before that trip is withdrawn, whether or not
  its own row has been closed yet, and after a restart too. Before means a lower sequence number in the
  node's one journal, never an earlier time of day, so a clock step changes nothing.
- A withdrawn proposal closes with the cause "agents stopped" and stays in the record. It never comes
  back at the reset. An agent proposes again from the state it then finds, and the 24-hour wait after a
  rejection does not apply.

The same act ends every remark and look-again of an agent and drops every message about one that has not
gone out ([assistant-and-operator.md](assistant-and-operator.md), "Stopping").

Two calls beside it are the design lead's:

- Proposals made by people stay open.
- An update that drains agents, AI off for the site, a suspension or a disabled agent withdraws
  nothing: the proposals stay until they expire, and the inbox shows the agent's state beside them.
  Nothing happens to them until a person reads one and approves it against a fresh plan.

## What this changes in other notes

Made in the same pull request:

- [api-agent-interface.md](api-agent-interface.md): the catalog entry gains the agent road and the job
  mark, and its effect classes a meaning; the stream names the jobs, fault case and device health
  topics; rule 7 names the writes that need no plan; the level table says what each level adds; the
  passages that said an agent never publishes follow the owner's answer; the tool table points here.
- [agent-experience.md](agent-experience.md): the watching paragraph, the tool count, and the token
  marked as an agent's.
- [configuration-identity.md](configuration-identity.md): the level and the own-draft rule of an agent's
  publish.
- [engineering-commissioning.md](engineering-commissioning.md): an agent writes no allow-list limit.
- [device-onboarding.md](device-onboarding.md), [driver-binding.md](driver-binding.md) and
  engineering-commissioning: an agent with the right may accept a device and enable points.
- [alarm-handling.md](alarm-handling.md): a proposal about an alarm lives as long as the site's setting.
- [troubleshooting-toolbox.md](troubleshooting-toolbox.md): four tools instead of five.
- [command-authority.md](command-authority.md): how a lease is renewed and recorded, what counts toward
  suspension, the agent road of a named action, and proposals in the Stop agents row.
- [operator-workspace.md](operator-workspace.md): the Stop agents sheet and the proposals inbox.
- [settings-and-rights.md](settings-and-rights.md): three settings in the AI and agents group, and which
  "never" rows take no proposal.
- [data-and-service-patterns.md](data-and-service-patterns.md): the job record and its `jb_` prefix.

## Build order

| Milestone | Work |
| --- | --- |
| v0.4 Serve | The read-only token marked as an agent's (AIO-630) |
| v0.5 Watch | The job record (AIO-985), with the history export (AIO-122) as its first user |
| v0.6 Command | The agent road field in the catalog and on named actions, with plan and commit; Stop agents refuses the marked token |
| v0.7 Diagnose | Surveys and captures as jobs |
| v0.11 Agents | The tools and the wider `kelva_watch` (AIO-160); proposal kinds and limits (AIO-158); alarm notes and proposals (AIO-103); schedule proposals (AIO-108); leases and `commands.renew` on the write path (AIO-187); suspension, shadow runs of its own drafts and the standing permission for notices (AIO-157) |
| v0.11.1 Energy | `kelva_energy`, with the energy operations (AIO-972) |

## Cases the tests must cover

- Every catalog change operation names an agent road, and every tool maps to an HTTP operation.
- Each row of "Not for agents" is refused for an agent that holds every grant its sponsor holds, and for
  a marked token.
- The `direct` list: an operation added to it without a change to the list fails the gate.
- A named action: one with no road is `none`; "release every override on this air handler" cannot be
  committed by an agent, only proposed; one that says `commit` but would release a person's claim fails
  the gate, and one whose target gained a person's claim after the plan is refused.
- A named action with no effect on a claim: acknowledge, shelve and out of service build as `propose`,
  and one of them that says `commit` fails the gate; so does a claimless action that is not listed and
  names any road but `none`. An agent's proposal to acknowledge 50 alarms reaches the inbox; 51, or one
  that holds a Critical alarm, is refused.
- An occupant request of each kind submitted, cancelled and ended by an agent whose grant names the
  request type, and by a marked token: refused, with no proposal made.
- Publishing: at level 3; at level 4 with another writer's row in the draft; with a read behaviour row;
  with the site's setting off; with a new device under a grant for one building, and under one for the
  site; with points whose polling would pass the network's request budget. A point an agent enabled
  refuses a command until a person puts it on the allow list.
- An allow-list limit, a level table row and a schedule edit sent to `kelva_draft_model`: refused by the
  schema. A proposed schedule edit leaves the site revision where it was.
- A shadow run: without the right; at level 3; with one row in the draft that a person wrote; of a library
  rule; with a gate that nobody recorded; with a vector that fails; with a sponsor whose right ended after
  the plan. Each is refused and nothing is published.
- The right: granted by an Administrator, who does not hold it; to a standalone agent; to a sponsored one
  whose sponsor has Fault work in another building only, which refuses the start; by an Administrator of one
  building for the whole site, refused. With agent publishing off: refused, and a run that is going goes on.
- A run that names a point the agent may not read, and one that only its sponsor may not: refused at the
  plan, and at the commit when the right ended in between. A right that ends during the run: the agent
  reads no value, trend or report of it.
- The third run of one agent, the fifth on the node, the sixth start in 24 hours, and the setting at 0. A
  start that would take a network over its budget. Two starts at once
  for the last place: one is refused. The 31st day of one program on one unit over three revisions, each from a
  draft of its own, before and after a person marks a report as read.
- A run that is parked, shed, or diverges after long agreement: no condition, no case, all in its report.
- An agent run that is taken over, made live or promoted on day 12: on day 14, and on day 30, it still runs. A
  promoted one keeps its claims. Each posts a condition when it is parked. Rolling that publish back brings no
  end date back.
- The agent, and an Operator on the Stop agents sheet, end a run that a person took over, a rule that went
  live, an active routine, and its old revision in the soak period: each refused. A run taken over
  between the opening of the sheet and the press: left alone. The Operator publishes nothing else.
- A new version beside a run that a person took over: both run. Beside an agent run: the old one ends.
- An agent run at its end date, also while the node is off, while it is parked, after a restore, and with no
  trusted clock (it goes on and says so); extended by a person; going on through Stop agents, and ended from
  that sheet by an Operator; not brought back by a rollback; with a proposal to promote it still open. None of them ever writes to a device.
- A promotion in the same moment as the end date, in both orders: either the routine is active and nothing
  retires it, or the promotion is refused. Extending and resuming a run whose retirement is stored: refused. A restart right after a retirement, with no trusted clock: the run
  stays retired.
- A point named by the agent: the run carries the mark, and going live or promotion is refused until a
  person has confirmed it. The confirmation leaves the binding revision, the deployment and its days as
  they were. The same after a person took the run over, and for a run that a person started from an agent's
  proposal: promotion is refused until the point is confirmed. An agent that may not read that point sees
  no value of either run, and an operator of the building still sees the active routine.
- A confirmation taken back while the routine is active: refused without the right to confirm, and without
  a choice of hold or run. With hold, the routine renews no claim, as with any
  hold. The deployment is flagged.
- A notice: with the permission off; for another person; by a standalone agent; a security notice; the
  monthly site summary; turning one off; the fourth in 7 days; again after an undo; while agents are
  stopped; one that asks to be told at once; a proposal to turn the permission on. None is added. After a
  restore the permission is off.
- A renewal of another writer's claim, an ended claim, a claim whose limit moved, and one during Stop
  agents. One on a virtual machine without the clock profile, and one whose point left the allow list.
  None writes to the device.
- A renewal while the store refuses writes: refused, with every claim's end unchanged. A batch with one
  refused claim: one journal entry that names every claim. A restart right after the answer keeps the
  new ends.
- An agent that disappears keeps nothing beyond its lease, however often it renewed before.
- The eleventh proposal, a duplicate, a replacement, `replaces` naming another agent's proposal or one
  for another target, a repeat after a rejection, a proposal whose alarm closes while a person reads it.
- Lifetimes and the wait after a rejection across a restart, across a clock step in each direction, and
  after a restart with no trusted clock.
- Stop agents with an approval in flight on either side of it, with a person's proposal open beside an
  agent's, an agent proposing the same act after the reset, and a restart between the trip and the
  closing of the withdrawn rows.
- A watch across a journal gap larger than one page, across a lost right, and with hostile text in a
  rejection reason.
- The marked token: a probe, a replay, a job cancel and a change refused; refused while AI is off for the
  site once that switch exists, and while Stop agents is tripped.
- Refusals that count toward suspension and each that does not.
- A job across a restart, at its deadline, cancelled while finishing, and read after its result expired.

## Options rejected

| Option | Why not |
| --- | --- |
| One tool per operation | Over a hundred tools; a model picks badly from a long list, and each costs context |
| One `kelva_call` tool taking an operation name | The schema could not be strict, and the grant could not shape the list |
| A tool per kind of change | Each would need its own plan, commit and refusal text, and one would sooner or later skip the plan |
| Renewing by planning the same value again | Two calls every few minutes per point, and a plan token spent on no change |
| Subscriptions or push to the agent host | Few hosts keep one open; the cursor works everywhere |

## What was not checked

No agent has used these tools. Every number here is a guess for the first agent trials and the bench to
correct: the proposal counts and lifetimes, the note limits, the limits on shadow runs and added notices,
two jobs for each agent, the page sizes, the
64 kB list size and the 5 second progress interval. Nothing was built.

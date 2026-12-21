# Design note: the agent tool set (AIO-932)

Status: approved as one design pass by the owner on 2026-12-21, written by the design lead the same
day. Design only: nothing here is built. It completes the first tool set of the
[API and agent interface note](api-agent-interface.md) (AIO-18) and the tool rules of the
[agent experience note](agent-experience.md) (AIO-569), whose five owner answers stand. The owner also
decided that day what Stop agents does to open proposals ("Stop agents and open proposals").

## Summary

The accepted notes promise agents more than the first tool set can carry. Diagnostics, schedules,
settings, logs, energy, reports and notes on alarms and cases have no tool. An agent can watch points
but not the answer to its own proposal, and it is told to renew a lease with no call that does so. This
note closes the list.

| Topic | Rule |
| --- | --- |
| Tools | 35 tools: the 19 of the first set and 16 more. Every agent promise in a note maps to one of them, or to "not for agents". |
| Changes | One road: `kelva_plan` and `kelva_commit` carry every change an agent may make itself, `kelva_propose` every change a person must make. No tool per kind of change. |
| Watching | `kelva_watch` also covers alarms, cases, deployments, device health, and the agent's own claims, proposals and jobs. |
| Leases | `kelva_renew` extends the agent's own claims, changes no value and costs no write budget. |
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
| A lease is at most 60 minutes, and the node releases the point when it runs out | [command-authority.md](command-authority.md), "Leases" |
| Jobs are cancelled at a deadline and never restarted by the node | [supervision-recovery.md](supervision-recovery.md) |

## The tools added

The first 19 stay as [api-agent-interface.md](api-agent-interface.md) lists them. A level is the lowest
that sees the tool; the grant decides the rest. Each tool reaches `/mcp` at v0.11 Agents if its
operation exists by then, and with its operation otherwise.

| Tool | Purpose | Level | From |
| --- | --- | --- | --- |
| `kelva_my_work` | This agent's own open items: claims with the lease left, proposals with their state, jobs, one-off schedule changes; one item in full by id, a job's result included | 1 | This note |
| `kelva_explain_point` | The point trace: each step from device to sample, and where it stops | 1 | Toolbox |
| `kelva_health` | Counters, states and health events for the site, a network, a device or a point | 1 | Toolbox |
| `kelva_exchanges` | Exchange log records, or a capture's counts by service, outcome and device; never raw frames | 1 | Toolbox |
| `kelva_run_diagnostic` | List a device's or network's tools with class and cost, or run a passive tool or a probe by name | 1 passive, 3 probe | Toolbox |
| `kelva_schedules` | Schedules, calendars, the preview, the timeline and drift | 1 | Schedules |
| `kelva_energy` | The energy ledger and emissions; the demand state, events and event reports | 1 | Metering, demand response |
| `kelva_reports` | Any report by kind and period: alarm metrics, the handover sheet, the site summary, coverage, commissioning readiness | 1 | Workspace, alarm handling |
| `kelva_model` | A draft and its plan, revisions and their difference, drift from files, the applicability table; a bounded SPARQL query where the graph path is on | 1 | Site model, configuration |
| `kelva_settings` | List and explain settings | 1 | Settings |
| `kelva_logs` | The node log with Read logs; the audit trail with Read audit | 1 | Logging |
| `kelva_replay` | Start a replay of a rule, program or draft over a window of history, as a job | 1, with Run replay | Histories, graph views |
| `kelva_note` | Add words, marked as the agent's: a note or analysis on an occurrence or a case, a draft work item, a handover or morning brief paragraph | 2 | Alarm handling, fault detection |
| `kelva_cancel` | Withdraw this agent's own open proposal, or cancel its own job | 1 | This note |
| `kelva_renew` | Extend the leases of this agent's own claims | 3 | Command authority |
| `kelva_draft_program` | Submit authoring text and vectors for a sequence or a fault rule, and get the admission findings | 4 | Sequence deployment, fault detection |

Four promises land in tools that exist:

- `kelva_alarms` also reads routes, rotas, who is on call, receipts and the notification timeline,
  never contact details.
- `kelva_deployments` also reads live logic values, a case's logic snapshot and point lineage, with
  the Read logic right.
- `kelva_draft_model` also drafts settings changes, schedule edits and allow-list limits. A person
  publishes them.
- The toolbox's `kelva_capture_summary` folds into `kelva_exchanges`: a capture is a stored set of
  exchanges.

A probe is level 3 because it puts traffic on the field network, which matches the Network doctor's
ceiling. It is charged to the agent's account inside the diagnose share.

**The list stays readable.** An agent sees only the tools its level and grants open, so an Observe agent
sees at most 27, and a role's allow list narrows that further. The gate fails when the full list, with
its schemas, passes 64 kB (a first guess, to tune at the first agent trial).

## One road for every change

`kelva_plan`, `kelva_propose` and `kelva_commit` take a **kind** of change. The kinds come from the
catalog: each change operation gains one field, **agent road**, which is `commit`, `propose` or `none`.
The plan's schema is one closed choice over the kinds the caller may use, each with its own strict
fields. A new change operation without the field does not build.

| Agent road | Kinds |
| --- | --- |
| Commit (level 3, inside its grant) | A command at the Agent level, a tuning input included; a named action it may invoke; a one-off schedule change inside the schedule's agent limits; acknowledge, snooze or dismiss a case of severity 3 or 4 that holds no posted alarm; publish a draft of label and additive changes only |
| Propose (level 2) | Everything in the row above; an override with an end date; bulk acknowledgement, a shelf, out of service, an upstream link, attaching an alarm to a case; an alarm rule or limit edit; a schedule, calendar or following edit; an operated setting; a route, rota or subscription; a set of fault rules to go live; a snooze or dismissal of a case of severity 1 or 2; a sequence promotion with its evidence; an opt out, a shed or a demand policy change; a survey, capture or scan plan; a recording or retention policy, an invalid span, an import mapping; a configured value; a handover of equipment from the BMS |
| None | The table "Not for agents" |

- **What an approver does.** The approver needs the right the operation itself needs. Approval plans
  again, shows the fresh plan and performs the act as that person, as AIO-18 settles.
- **A proposed edit of configured fields** holds the edit and the revision it was read from. Approval
  publishes it in the approver's name after the fresh plan. An approver who may edit drafts but not
  publish gets it as a draft of their own. A schedule proposal is this kind.
- **Proposed facts are not proposals.** Classes, relations and bindings go into a draft with
  `kelva_draft_model` and wait in the classification review ([site-model.md](site-model.md)).
- **What additive covers for an agent** (a new device, enabling a point) is an open owner question in
  AIO-894. This note takes the publish step's answer, whatever it becomes.

### Not for agents

No tool exists for these, and the decision function refuses them on any door.

| Act | Instead |
| --- | --- |
| Trip or reset a stop switch; use the Emergency level; take over another writer's value | None |
| Acknowledge, shelve, take out of service, own or pass an alarm; send, mute or pause a notification | Propose, where the table above lists it |
| Accept a fact or a device; promote; make a rule live; publish anything beyond label and additive | Draft or propose |
| Approve any proposal, its own or another's | None |
| Close a case, label an episode, change a severity | Note on the case |
| A test write, an observation, a commissioning run, the "in commissioning" mark, a sign-off | Draft the script or the text |
| Start a survey or a capture; any device action; an engineering write | Propose the survey or capture; nothing for the rest |
| Change a setting; change the allow list or the level table | Draft or propose |
| Agents, people, grants, tokens, webhooks, secrets, certificates | None |
| Update, backup, restore, the support bundle, restarting or parking a part | Say so in a note |
| Seal or revise an energy month, choose a factor set | Propose meter facts in a draft |

## Watching

`kelva_watch` takes one or more topics and a cursor. The topics and their event shapes are the event
stream's, so both doors tell the same story.

| Topic | Selection | What arrives |
| --- | --- | --- |
| Points | Ids or a filter, at most 500 | The latest sample per point; older ones are coalesced |
| Alarms, cases | Equipment, a filter, or ids | Raised, changed, ended; opened, re-tested, closed |
| Deployments, device health | Equipment, networks or devices | A change of mode or state |
| Own claims | None: always the caller's | Shadowed, released, expired, lost, with the cause |
| Own proposals | None: always the caller's | Approved, changed and approved, rejected, expired, closed with its subject, withdrawn by a stop |
| Own jobs | None: always the caller's | Progress at most every 5 seconds; done, failed, cancelled |

- A call waits at most 30 seconds and returns at most 200 changes, then a cursor. Events are never
  coalesced or dropped in silence: when the journal no longer holds what was missed, the answer says
  `reset` and gives the present state.
- **A person's answer comes back.** A rejection or a change carries the reason the person typed, as
  untrusted text, and the role that decided. It never carries the person's name.
- Rights are checked at every call, for every row. A subject the agent may no longer read ends with
  `no_longer_visible`.
- Alarm text and names arrive in the untrusted envelope. A watch never writes.

## Renewing a lease

`kelva_renew` wraps `commands.renew`: 1 to 50 of the caller's own live claim ids, and a lease length no
longer than the grant's ceiling.

1. **No value.** A renewal repeats the claim's value. A new value needs a plan. Rule 7 of AIO-18 reads
   with this: a release and a renewal are the two calls that need no plan token.
2. **The same decision.** Each claim is judged as if it were written now: grant, sponsor, scope, limits
   against the sequence's present value, stop switches, who owns the equipment. A refused renewal names
   the rule and leaves the claim to end at its present lease.
3. **The end only moves later**, to now plus the lease. A shorter length changes nothing. A repeat is
   harmless, so the call takes no idempotency key.
4. **Cost.** One call from the call budget, and no write budget, because nothing is sent to the device.
   Same-value renewals are counted for the activity page and not journaled one by one.
5. **Each claim gets its own answer.** A claim that has ended returns `claim_ended` with its cause, and
   is never placed again by a renewal.
6. **Renew at half the lease.** Under load a renewal is shed like any other call, and only a release is
   exempt. An agent that renews at half its lease has time to try again; one that cannot loses the
   point to the level beneath, which is the safe side.

A person's override has an end date, not a lease. It is extended by a new plan.

## Limits on proposals

| Limit | First value | On breach |
| --- | --- | --- |
| Open proposals per agent | 10 (setting, 1 to 50) | `proposal_limit`, with the ids of its open ones |
| Open proposals per node, all authors | 200 | `proposal_limit`; people keep 50 of the 200 |
| Same agent, same act, same target | One open | `proposal_duplicate`, naming the open one. To change it, send the new plan with `replaces`; the old one closes as replaced |
| The same act, target and value after a rejection | 24 hours | `proposal_rejected`, with the person's reason. A different value, or a new occurrence, is a new proposal |
| Lifetime of a proposed act on equipment, an alarm or a case | 24 hours at most | It closes as expired |
| Lifetime of a proposed edit | 7 days at most | It closes as expired |

- A proposal about an alarm or a case also closes when its subject closes.
- Two agents may propose the same act. The inbox shows them as one row with both reasons, and approving
  one closes the other as replaced.
- An agent proposal never sends its own notification. It reaches people through the inbox and their
  subscriptions.
- The numbers are first guesses, tuned on the bench with the alarm flood scenario.

## Long work is a job

An operation that may outlast its call is marked **job** in the catalog, and always answers with a job.
Surveys, captures, replays, trials over history and history exports are jobs, for people and agents.

| Field | Rule |
| --- | --- |
| Id | `jb_`, minted, in the prefix register. A commissioning job is another record (`cj_`) |
| State | Queued, running, done, failed, cancelled. Failed carries a code |
| Progress | Done and total in a named unit, or "unknown". Never a guessed percentage |
| Deadline | Set per kind. At the deadline the job ends as failed with `deadline` |
| Result | A page through the job's own read, or a file's digest; kept 24 hours, then `result_expired` |
| Cost | The estimate at the start, and the real figure at the end |
| Owner | The caller. Others see it with the right to read its subject |

- `jobs.read`, `jobs.list` and `jobs.cancel` are ordinary operations, and jobs are a topic on the event
  stream. The workspace uses the same record for its progress bars.
- An agent has at most 2 jobs open. Another is refused with `job_limit`.
- Cancel is honoured at the job's next step and always allowed to its owner. A person with the right to
  start that kind may cancel anyone's.
- A restart ends every job as failed with `node_restarted`, and the caller starts it again if it still
  wants it. Stop agents, a suspension or a disabled agent cancels that agent's jobs.
- The protocol's own tasks extension stays unused in v0.11 (AIO-569). If it is taken up later it wraps
  this record.

## Suspension

Notes and issues differ on what suspends an agent. The rule: refusals by the decision function in a
short window, a write budget breach included, count toward the threshold. A call-rate answer, a
proposal or job limit, `state_moved` and a shed call do not, because an agent that waits as told has
done nothing wrong.

## Stop agents and open proposals

Decided by the owner on 2026-12-21: tripping Stop agents withdraws every open proposal an agent made.

- It happens in the same act as the release of agent claims, and Stop automation does it too, since it
  stops agents as well. The confirmation sheet counts the proposals and lists them first.
- An approval committed before the stop stands. One that arrives after it is refused with
  `proposal_withdrawn`.
- The switch lives in the command ledger and proposals do not, so an approval compares the proposal with
  the last trip in the ledger. An agent's proposal older than that trip is withdrawn, whether or not its
  own row has been closed yet, and after a restart too.
- Proposals made by people stay open.
- A withdrawn proposal closes with the cause "agents stopped" and stays in the record. It never comes
  back at the reset. An agent proposes again from the state it then finds, and the 24-hour wait after a
  rejection does not apply.
- An update that drains agents, AI off for the site, a suspension or a disabled agent withdraws
  nothing: the proposals stay until they expire, and the inbox shows the agent's state beside them.

## What this changes in other notes

Made in the same pull request:

- [api-agent-interface.md](api-agent-interface.md): the catalog entry gains the agent road and the job
  mark; the stream gains the jobs topic; level 4 and "Never offered" no longer say an agent never
  publishes, since the owner allowed label and additive changes; the tool table points here.
- [agent-experience.md](agent-experience.md): the watching paragraph and the tool count.
- [troubleshooting-toolbox.md](troubleshooting-toolbox.md): four tools instead of five.
- [command-authority.md](command-authority.md): how a lease is renewed, what counts toward
  suspension, and proposals in the Stop agents row.
- [operator-workspace.md](operator-workspace.md): the Stop agents sheet and the proposals inbox.
- [settings-and-rights.md](settings-and-rights.md): three settings in the AI and agents group.
- [data-and-service-patterns.md](data-and-service-patterns.md): the `jb_` prefix.

## Build order

| Milestone | Work |
| --- | --- |
| v0.6 Command | The agent road field in the catalog, with plan and commit |
| v0.7 Commission | The job record with the first survey and capture |
| v0.11 Agents | The tools and the wider `kelva_watch` (AIO-160); proposal kinds and limits (AIO-158); alarm notes and proposals (AIO-103); schedule proposals (AIO-108); leases and `commands.renew` on the write path (AIO-187); suspension (AIO-157) |
| v0.12 First release | `kelva_energy`, with the ledger's last pieces |

## Cases the tests must cover

- Every catalog change operation names an agent road, and every tool maps to an HTTP operation.
- Each row of "Not for agents" is refused for an agent that holds every grant its sponsor holds.
- A renewal of another writer's claim, an ended claim, a claim whose limit moved, and one during Stop
  agents. None writes to the device.
- An agent that disappears keeps nothing beyond its lease, however often it renewed before.
- The eleventh proposal, a duplicate, a replacement, a repeat after a rejection, a proposal whose alarm
  closes while a person reads it.
- Stop agents with an approval in flight on either side of it, with a person's proposal open beside an
  agent's, and an agent proposing the same act after the reset.
- A watch across a journal gap, across a lost right, and with hostile text in a rejection reason.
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

No agent has used these tools. The limits, the 64 kB list size and the 5 second progress interval are
guesses for the first agent trials and the bench. Nothing was built.

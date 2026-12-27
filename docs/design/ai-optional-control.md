# Design note: AI-optional control

Exported on 2026-12-19 from the accepted note. This file is now the source: amend it by pull request. Diagrams were not exported; a line in italics marks where each one stands in the original.

Status: accepted by the owner on 2026-12-19 as the baseline. Amended on 2026-12-19 with the corrections of the cross-feature reviews; where a later accepted note decided a point differently, the later note wins, and the section “Amendments after the cross-feature reviews” at the end lists each change and its source.

AI is an optional client of the platform, never a part of the control loop. Every building runs, alarms and is fully operable with AI switched off; AI makes people faster when it is on.

## Principles

1. **Deterministic control is the floor.** Equipment is driven by sequences running in the engine, which gives the same outputs for the same inputs every time. No model inference sits between a sensor and an actuator.
2. **AI is a client, not a component.** An agent uses the same public API as a person, with an identity, a role and an audit trail. There is no private path for AI.
3. **Every AI feature has a manual path.** If an agent can do it, a person can do it through the interface with AI off. AI changes how fast the work goes, not whether it can be done.
4. **Agent writes are bounded by the host, whatever they target.** An agent may propose or set setpoints, schedules, modes and configuration within limits. At level 3 it may also command an output directly, such as a valve or damper, inside limits and with an expiry. The host’s safety case therefore covers direct output writes: range, rate of change, interlocks and release on expiry are all enforced on the deterministic side.
5. **Losing AI changes nothing that is already running.** When the model, the network or the subscription goes away, the last accepted configuration keeps running and the interface stays whole.
6. **Anything AI authors passes the same gate as human work.** A generated sequence or fault rule is verified by vectors and replay before it can be deployed, exactly like a hand-written one.
7. **AI is off by default and switched on per site, per role and per capability.** Some owners and some regulated sites will never enable it; they get a complete product.

## Where AI sits

*Diagram: An agent reaches equipment only through the same API and limits as a person (platform layers · where AI attaches)*

Remove the dashed box and every layer below it is unchanged. The host is the one place where limits, priorities and fail-safe policy are enforced, for people and agents alike.

In the first release the host is a site node that supervises existing field controllers. The field controllers keep their own local loops, so the node’s fail-safe duty is narrower: when the node stops or its data goes stale, its writes are released and each controller falls back to its own defaults. The engine runs supervisory sequences (resets, scheduling, demand limiting) and fault rules on the node.

## AI on versus AI off

Each capability is complete in the AI off column. The AI on column is the same capability made faster or easier.

| Capability | AI off (always available) | AI on (adds) |
| --- | --- | --- |
| Control loops and sequences | Engine runs deterministic sequences every tick | Nothing. AI is never in the loop |
| Fail-safe and interlocks | Host policy and device-level defaults | Nothing |
| Fault detection | Rule library runs deterministically and raises faults with playbooks | Root-cause ranking across faults, plain-language explanation |
| Alarms | Priorities, routing, grouping by equipment, acknowledgment, and a “since you were last here” summary from the journal (AIO-175) | Triage, grouping by likely cause, a paragraph in the brief, and remarks beside the alarms and cases on Now ([assistant-and-operator.md](assistant-and-operator.md)) |
| Point mapping and tagging | Discovery wizard, templates, rule-based name matching, bulk edit | Proposed mappings and tags for review |
| Sequence authoring | Library, block editor or text form, simulation and replay | Draft from a written specification, generated test vectors |
| Operator questions | Search, semantic query, trend viewer, output trace through the logic | Natural-language questions answered with linked evidence |
| Setpoints and schedules | Manual edits within limits | Proposed or bounded automatic adjustments |
| Optimization (reset, demand limiting) | Standard reset and limiting sequences from the library | Supervisory tuning of the parameters those sequences expose |
| Keeping watch | Alarm rules, subscriptions, follow-up dates, and the briefs at the start and the end of the day | The assistant looks between the briefs, says what is worth a look, and interrupts only for one of four reasons ([assistant-and-operator.md](assistant-and-operator.md)) |
| Reports | Templated reports and exports | Narrative summaries |
| Occupant requests | Bounded request actions sent by a tenant app through the API, or by staff on an occupant’s behalf through the same operations (the Occupants page, [occupant-services.md](occupant-services.md)) | Conversational intake routed to the same bounded actions |

The test for any new feature: describe its AI off behavior first. If there is none, the feature is not ready to design.

## Autonomy levels and guardrails

An agent’s autonomy is set by the grants defined in the API and agent note (AIO-18), which replace the defaults first guessed here. The levels below describe what those grants can allow.

| Level | Name | What the agent may do | Example |
| --- | --- | --- | --- |
| 0 | Off | Nothing. No AI features are shown | A site that has not enabled AI |
| 1 | Observe | Read data and explain | “Why is AHU-3 hunting?” |
| 2 | Propose | Draft an action that a person approves | A proposed schedule change waiting in a queue |
| 3 | Act within bounds | Change approved parameters or command outputs directly inside set limits, with an expiry; on expiry its writes are released, and any rollback is a person’s act | Reset a supply air temperature setpoint within plus or minus 2 °F |
| 4 | Author | Draft sequences, rules and configuration that pass verification, then a person deploys | A new fault rule with vectors |

Guardrails that apply at every level:

- **Writes go through one command path** with a dedicated agent priority that sits below operator and life-safety priorities, so a person always wins. On BACnet the operator, agent and sequence slots in the 16-level priority array are set per site at commissioning and can be changed while the site is live. A standard default may be added later; sites are expected to modify it.
- **Every agent write carries a bound, a reason and an expiry.** When it expires or the agent goes silent, the value is released to the sequence.
- **Limits are enforced by the host, not by the agent.** Range, rate of change, number of writes per hour and equipment scope are checked on the deterministic side.
- **Two stop switches** per site replace the one kill switch first proposed here (decided 2026-12-19, defined in AIO-15). Stop agents sets every agent to level 0, releases all agent writes and removes the one-off schedule entries agents made. Stop automation also releases the writes of sequences and the other automation.
- **No agent can raise its own level,** edit its own limits or approve its own proposal.
- **Everything is logged** with the agent identity, the sponsoring user, the inputs it saw and the effect.

## Failure modes

Each layer degrades to the one below it. AI is the first thing to go and the least important to control.

| What fails | What keeps working | What the user sees |
| --- | --- | --- |
| AI model or provider | Control, faults, alarms, the full interface | AI panels show “unavailable”; agent writes expire and release; pending proposals stay queued |
| Internet or cloud link | Local host, control, local interface, local history buffer | A banner; remote and portfolio views are stale; data syncs on reconnect |
| Agent misbehaves (bad or excessive writes) | Control within host limits | Writes are refused with a reason; the agent is dropped to observe after repeated refusals (guess at the rule) |
| Stale or bad sensor data | Host fail-safe policy for that input | The affected sequence holds or goes to its defined safe state; an alarm is raised |
| Host process stops | Field devices on their own logic; BACnet slots and plain registers keep the node’s last values until the node is back (command-authority.md, “The hard stop”) | Device-side fallbacks (a heartbeat or a timer) release where the controller has one |
| Field controller fails | Hardwired safeties (freeze stat, high static, smoke) | The life-safety layer, which this platform never replaces |

The fourth and fifth rows are the host’s job, not the engine’s. The engine refuses a frame with a missing or non-finite input and leaves staleness limits, fault reactions and safe state to the host.

## UX guidelines

- **The interface is complete with AI off.** AI appears as an assistant panel and as suggestions inside existing screens, never as the only route to a function.
- **Mark AI output as AI.** A suggestion, a summary and a proposed value each carry a visible label, the evidence behind them and a confidence statement in words.
- **Proposals look like diffs.** The person sees current value, proposed value, bound, expiry and predicted effect, then approves, edits or rejects.
- **Show who is in control of each point:** sequence, operator override, agent write or schedule, the same way everywhere.
- **Undo is one action.** Any agent change can be reverted from the place it is shown.
- **No dead ends when AI is down.** An AI panel that cannot answer links to the manual tool that can.
- **Do not train dependence.** Core operator tasks keep their direct controls so skills stay current and an outage is routine.

## AX guidelines

Agent experience is the quality of the platform as seen by an agent. A well-described platform also serves human developers, so AX work is not wasted on sites that keep AI off.

- **One API for people and agents.** The agent surface (for example a Model Context Protocol server, guess) is a thin layer over the public API, not a second system.
- **Meaning travels with data.** Every point carries its equipment, quantity, unit and role from the ontology, so an agent never infers meaning from a point name.
- **Tools are typed, small and discoverable.** Each tool states its inputs, units, limits and side effects in a machine-readable schema.
- **Every write has a dry run** that returns the predicted effect, the limits that apply and whether it would be refused.
- **Refusals are structured.** An error names the rule that refused, the allowed range and what to do next, in a stable code as well as a sentence.
- **Permissions are readable.** An agent can ask what it is allowed to do on this site before it tries.
- **Simulation is a first-class target.** An agent can run a sequence or a rule against recorded history or a simulated plant, using the engine’s replay, before proposing anything for real equipment.
- **Context is bounded.** Queries page and summarize so a large site does not flood a model’s context.
- **Provenance is returned with answers:** the points, time ranges and rules behind any result, so an agent can cite its evidence to a person.
- **Deterministic text formats** for sequences, rules and configuration, so agent-authored changes diff and review like code.

## What the repositories give us today

The control floor exists; the host that enforces this note does not. Status as of December 2026.

| Need | Today | Gap |
| --- | --- | --- |
| Deterministic execution | open-control-engine v0.12.0: same inputs give the same outputs, with replay records and bit-exact goldens | None for this note |
| Verified sequences and rules | open-control-library v0.3.0: 137 fault rules, each replayed against vectors and mutants at a pinned engine commit | The same gate needs to be reachable for agent-authored content |
| Semantic context | open-control-ontology v0.1.0: a small Brick extension used by the library’s point dictionaries | Coverage is narrow; live sites are not yet modeled |
| Fail-safe policy | The engine states it has none of its own and lists the host’s duties in its host responsibilities document | A host must own staleness limits, safe states, interlocks and actuation |
| Command path with priorities and expiry | rusty-bacnet 0.16.0 and rusty-modbus 0.1.1 can write to devices | Nothing arbitrates sequence, operator and agent writes |
| Identity, limits, audit for agents | None | All of it |
| Agent interface | None | API, schemas, dry run |

The engine’s design already matches principle 1. It has no network listener, no async runtime and no database, and it refuses incomplete or non-finite inputs instead of guessing. That makes the host the single place where AI policy, safety policy and actuation meet.

## Guesses and open questions

Guesses made in this draft:

- AI is off by default and a new site starts at level 1 when enabled. Superseded: autonomy is granted as AIO-18 defines.
- Which outputs an agent may command directly is granted per equipment class, and none are granted by default.
- The host refuses a site configuration that puts the agent priority at or above the operator priority.
- The agent surface is a Model Context Protocol server over the public API.
- The model sits behind a provider interface; nothing else in this note depends on which model is used.

Questions for the owner:

- [ ] Decided 2026-12-18: the open core ships the level 3 mechanism (bounded writes, limits, expiry, rollback, kill switch). Predictive and learning optimizers that use it are commercial. Later decisions replaced the kill switch with two stop switches and the rollback with release on expiry and a person’s rollback; the mechanism stays open core. The decision first made the agents commercial too; since 2026-12-19 the assistant’s role runner and its roles are open, all seven with Front desk (AIO-345; owner, 2026-12-24).
- [ ] Decided 2026-12-18: an agent may command outputs directly, within bounds, at level 3.
- [ ] Decided 2026-12-18: version one uses a cloud model behind a provider interface, designed so a local model can be added later. Air-gapped sites run with AI off until then.
- [ ] Decided 2026-12-18: BACnet priorities for agents are set per site and editable when live. A standard default may come later.
- [ ] Decided 2026-12-18: the host is built new in this platform, on the engine’s public facade and the drivers. The engine roadmap and its reference host after 1.0 are unchanged.

## Amendments after the cross-feature reviews

Made on 2026-12-19, in place in the text above, by owner decision (fold the review corrections into the accepted notes). Sources: the command and safety review (C, G) and the gaps review. No owner decision was changed: this note was accepted first, and the three points below were decided later in other notes, which win.

1. One kill switch is now two stop switches, Stop agents and Stop automation, as decided on 2026-12-19 and defined in AIO-15 (C9).
2. Stop agents also removes the one-off schedule entries agents made (G6, decided; AIO-56).
3. There is no automatic rollback: on expiry or failure writes are released, and rollback is a person’s act (C9; AIO-31 decision).
4. Autonomy is set by the grants of AIO-18; the early level defaults here are superseded (C9).
5. The alarms row gains its AI-off twin of the morning brief: a “since you were last here” summary from the journal, in the operator workspace (gaps review, S14; AIO-175).
6. The row “Keeping watch” joined on 2026-12-24 (owner, AIO-1253): the assistant comes to the operator within rules, and what it does has a way without it.

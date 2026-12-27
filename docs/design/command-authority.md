# Design note: command authority (AIO-15)

Exported on 2026-12-19 from the accepted note. This file is now the source: amend it by pull request. Diagrams were not exported; a line in italics marks where each one stands in the original.

Status: accepted by the owner on 2026-12-19 with all eight decisions answered, after the owner’s review. Design only; nothing here is built or tested. Linear issue AIO-15. Amended on 2026-12-20 by the priority array pass (AIO-780) and on 2026-12-21 after its cross-note pass (AIO-816 to AIO-823). Amended on 2026-12-19 with the corrections of the four cross-feature reviews; the section “Amendments after the cross-feature reviews” lists each change and its source.

**Amended by [remote-administration.md](remote-administration.md) (AIO-560, owner, 2026-12-20).** “Local” for the Emergency level means console or site network, never any remote road: a VPN interface on the host, an address in a declared remote range, or the site link. Any Administrator may reset a stop switch from a remote session with a second factor in the last 5 minutes.

**Amended by the scheduling pass (AIO-56, 2026-12-20).** A slot a field schedule holds cannot be taken over: the schedule writes it again at its next transition, so a takeover would fight it (“Other writers on the same device”).

**Amended by the building occupants review (AIO-159, owner, 2026-12-21).** Overlapping after-hours requests are all kept behind one Request claim, which ends at the latest of their ends. By the design lead’s call, requests end with their claim and are never brought back (“Two writers at one level”; [after-hours-requests.md](after-hours-requests.md)).

**Amended on 2026-12-24 (owner, AIO-157).** Every point starts closed to agents until an Administrator opens it (“Points that agents keep off”).

**Amended by the priority array pass (AIO-780, owner, 2026-12-20).** Every commandable point has one priority array of sixteen slots with a relinquish default. A device array is the device's own, mirrored as before; a virtual array is kept by the node where the protocol has none. The section “One priority array for every point” states the model, and the level table maps levels to slots used on every point.

## Summary and recommendation

Every write to equipment on a Kelva site node goes through one service, command authority, which checks the right, checks the bounds, records the intent and only then lets a driver touch a device. No driver accepts a device-changing call from anywhere else. People, schedules, sequences, demand response and agents all use it the same way.

The recommended design, in seven points:

1. **A ledger of claims.** A write is a claim: one writer, one point, one named level, a value, a reason and an end time. Claims are stored in SQLite before anything is sent, so a crash never leaves a write the node does not know about.
2. **Named levels, numbered only at the device.** The node ranks writers by seven named levels (Emergency, Operator, Demand, Agent, Request, Sequence, Schedule). A per-site table maps each level to a slot of the priority array, on every point, device or virtual. The table is data and can be edited live.
3. **Closed by default.** A point cannot be commanded until it is on the site’s allow list, and a writer cannot command it without a grant. A new site has no agent grants at all.
4. **Every write ends.** Each claim has an expiry or a renewal rule. Ending a write is a checked procedure per protocol: release and read back on BACnet; on a virtual array, write the next value only over one of the node’s own.
5. **Other writers are respected.** The node never writes into a priority slot that holds someone else’s value, never releases blind, and reports its own write as shadowed when a stronger slot is in control.
6. **Raising authority is slow, lowering it is never blocked.** A new or stronger claim needs a durable record first. A release, an expiry or a stop goes ahead even when storage or budgets fail.
7. **One audit** entry per decision, written to the node’s one journal in the same transaction as the claim, which answers who wrote, under whose authority, and why an output has its present value.

The owner answered the note’s eight questions on 2026-12-19, each as recommended. The answers are in the section on owner decisions and in the text they affect.

## Decisions this note respects, and its scope

The owner has settled these, and they are not reopened here.

| Decision | What it means for this note |
| --- | --- |
| The first release is a site node that supervises existing field controllers | Most commandable points live on someone else’s device. Where the device holds a priority array, the node mirrors into it; where it holds none, the node keeps a virtual array (“One priority array for every point”) |
| The host owns the fail-safe policy; field controllers keep their own loops | The node’s fail-safe is to release its writes so each controller falls back to its own logic; on a virtual array with a fixed relinquish default the node writes that default instead, and on a shared point it hands the point back to the other writer |
| The platform works fully with AI off | Nothing in the write path depends on an agent or a model |
| Agents may command outputs directly, within bounds | Bounds, leases and the stop switch are enforced by the node, not by the agent |
| The mechanism for bounded agent writes is open core | Everything in this note is open |
| BACnet write priorities are set per site and can be edited live | Priority numbers are data in a site table, never constants in code |
| The permission engine is Cedar, chosen after a trial (AIO-59, decided 2026-12-20) | This note states the rights model and the cases. [Configuration and identity](configuration-identity.md) says how the node uses Cedar |
| Demand response acts through a demand state below the operator (AIO-58) | The level table has a Demand level |
| Occupants and tenants reach the platform through the API only | Their requests arrive as bounded actions, not as point writes. A request action claims at its own Request level (decided 2026-12-19) |

**In scope:** writes from the node to field devices by any writer, the rights and bounds that gate them, how they end, what happens on failure, and the audit record.

**Out of scope, with the owning note:** how the permission engine is used (AIO-17), driver and point mapping detail (AIO-8), input staleness inside the control runtime (AIO-7), what the demand state contains (AIO-58), how a sequence is deployed and bound (AIO-31), the API and agent tool shapes (AIO-18), the operator screens (AIO-37), and writes that outside systems make into objects the node serves over BACnet (AIO-8 and AIO-19).

## The model: writers, points, claims and one write path

Five terms carry the whole design.

| Term | Meaning |
| --- | --- |
| Point | A commandable value on a field device, or a writable node-held point with no device (see “Points with no device”). A device point is either prioritized (a BACnet commandable object, a Haystack writable point) or plain (a Modbus register or coil, a BACnet property with no priority array) |
| Writer | An identity that asks for a write: a person, an agent, a deployed sequence, a schedule, or a service such as demand response or an occupant request action |
| Level | A named rank of authority. A stronger level wins over a weaker one on the same point |
| Claim | One writer’s command on one point at one level: value, unit, reason, start, expiry and state |
| Ledger | The tables that hold claims, grants, the level table and the stop state, in the node store: one SQLite file that also holds every crate’s configured and operated tables and the journal. History samples keep their own store (AIO-55) |

Words used in every note: *another writer* is any party other than the node that writes a point (a BMS, a technician’s tool, another Modbus master), except a field schedule, which is always named as its own holder and is never another writer’s value. What the node sees of another writer is an *outside value*: in a slot of a device array, or over a virtual array. The event is “outside override seen”, and the override register lists an outside value as an *outside override*. Older words (foreign slot, foreign value, held by another system, outside writer) mean the same and are replaced as notes are amended (AIO-823).

A write request names the writer, the point, the level, a value or a release, a reason and a lease. It passes these steps in order:

1. **Identify.** The API authenticates the caller. The control runtime and the scheduler carry service identities that only the node can mint.
2. **Check the right.** The writer needs a grant for Write on this point at this level, or for Invoke on a named action. No grant, no write.
3. **Check the point.** It must be on the allow list and, for automation, qualified by a test write, with an observed physical effect for a direct output (see “Two gates”). For automation, no confirmation of the device by a person may be owed (AIO-8), and at a site with a building management system (BMS) the node must be the equipment’s automation owner (AIO-19). While another device answers at the device’s address, every write is refused, a person’s included. A device action or an engineering write names a device, not a point: in place of the allow list it must be enabled for that network or device, and at a site with a BMS for that device (see “One path” below). The stop switches are checked here. On a virtual machine without the clock profile, a new claim or a renewal at any level except a person’s is refused here too (AIO-405).
4. **Check the bounds.** Value limits, rate of change, write budget, and a lease that is present and no longer than the grant allows.
5. **Decide against the ledger.** Is this level free on this point, held by the same writer, or held by another?
6. **Dry run stops here** and returns the plan: the decision, the limits that applied and the predicted present value.
7. **Commit.** The claim and its audit record are written in one transaction, before any device traffic. A release never waits for that longer than its limit (“Rules for every protocol”, Intent first).
8. **Actuate.** A lane per device reads the point, checks for another writer, writes, and reads back.
9. **Report** one of four outcomes: applied, shadowed (with the level in control), refused (with a rule code), or failed (with a device code).

A refusal carries a stable code, the rule that refused, and the allowed range, so a person or an agent can act on it.

**One path, checked by the build.** The drivers’ device-changing functions are called from one module only. A lint in the build fails any other call site. That covers more than values: time synchronisation, device reinitialise and alarm acknowledgement also change a device, so they go through the same path. None of them is an Invoke. Each is a device action: one ledger entry kind beside property writes, one shot, with its own right, audited, read back where the protocol allows, and off by default per network or device. Field schedule writes and the node's alarm recipient entry (adding or removing the node's own entry in a controller's Notification Class recipient lists, [remote-administration.md](remote-administration.md)) are device actions too. The driver’s write half gains these calls, and only command authority holds them (AIO-8). The full list is the rights register's “Each device action” row ([settings-and-rights.md](settings-and-rights.md)); the ones named here are examples. **Engineering writes** take the same path under the Engineering write right and are off until an Administrator enables them in the same way. They need no allow list entry, except where the property is one a point of the site carries: then that point's entry, limits and claim rules hold too ([remote-administration.md](remote-administration.md), “Toolbox engineering mode”).

**Safety asymmetry.** Anything that raises authority (a new claim, a stronger level, a longer lease, lifting a stop) needs the durable commit and the audit record first. Anything that lowers it (release, expiry, a stop) proceeds from memory if storage fails or is slow and is never held back by a budget.

### Points with no device

The point table has three source kinds in one pt\_ id space, with one quality set and one history (agreed by the command and safety and data flow reviews).

| Kind | Who writes it | Rules |
| --- | --- | --- |
| Field | A driver, from a device | Everything in this note |
| Published | One named node service, never through the ledger | No command levels; the publisher says ok or bad, and the point table the rest. Schedule outputs, demand state, instance outputs, derived points (AIO-194) |
| Node-held, writable | The ledger only | The levels resolve on the node: the strongest live claim, else the point’s default (AIO-165) |

Rules for writable node-held points: each declares a unit, a range, a fastest change and a default. A value out of range is refused, never clamped; a site may narrow the range, never widen it. They are exempt from the on-site test write and meet every other gate, including both stop switches. On loss the point falls to the next claim or the default. The default is the relinquish default of the point’s virtual array, an operated field (AIO-17), changed by a person with a recorded act. The default and standing claims survive a restart, and a fall-back to the default is recorded, never silent. They are not served over BACnet in the first release. The demand target is the first user. Release v0.6 at the earliest.

A binding that needs the value beneath a level (AIO-166, v0.15 Peak) reads the point’s priority array below that level: the node’s own lower claims and the lower slots of other writers, then the relinquish default. Device and virtual arrays answer the same way. It has its own age limit, the input gate holds when the slots cannot be read, and the binding records the slot it resolved to. Strategies prefer offsets and level targets, and ask for the value beneath only where they cannot be written otherwise.

### One priority array for every point

Decided by the owner on 2026-12-20 (AIO-780): every commandable point, whatever its protocol, has one priority array in the shape the BACnet standard defines for a commandable object (Clause 19.2): sixteen slots, the strongest that holds a value wins, and a relinquish default when none does. The ledger, the driver contract, the API, the override register, the dry run and the workspace read this one shape.

| Part | Meaning |
| --- | --- |
| Slots 1 to 16 | Each empty or holding a value and its holder: a claim of the node (its cl\_ id); a field schedule, observed (the node only reads that Schedule object) or managed (the node writes its content), when its references name the point and its Priority\_For\_Writing is the slot (schedules-calendars.md); another writer, named where the device reports it; or unknown |
| Relinquish default | The value when every slot is empty, and whether it is fixed or follows another writer |
| In control | The slot that wins, the relinquish default, an outside value, or “left at” a value (below) |
| Present value | What the device reports, with its read problem if any |
| Outside value | Virtual arrays only: the device holds a value that is not one of the node’s values (below), with the time it was first seen |

There are two kinds of array.

- **Device array.** The device keeps it: a BACnet commandable object, a Haystack writable point (16 levels and a default, patterned on BACnet). The node reads it, mirrors each of its levels to its own slot and reads the holders where the device reports them (Value\_Source\_Array on BACnet, Clause 19.5; the writer column of a Haystack write array). Every rule of this note about other writers applies, and nothing in this section changes it.
- **Virtual array.** The node keeps it in the ledger, for a point whose protocol has no array: a Modbus register or coil (once Modbus writes are built, after v0.12; until then its write model is “none”), a BACnet property with no priority array, an OPC UA variable, a readable KNX object, an MQTT point with a state topic, an echoed Sparkplug metric, and every writable node-held point. Only node claims occupy its slots, and the node resolves it exactly as Clause 19.2 does. A node-held point is a virtual array with no driver: it resolves and never writes. Commanding a BACnet property with no priority array is new in v0.6; v0.1 refuses it as not commandable.

A point whose write model is “none” (an MQTT command topic with no state topic, a KNX object that cannot be read) has no array and cannot be claimed by anyone.

The site’s level table gives every level the same slot on every array, device or virtual, and slots 1, 2, 5, 6 and 16 stay empty on virtual arrays. The one exception is Emergency at slot 5 on each BACnet device whose slot survey shows slot 5 unused there: that mapping applies to the device arrays of that device only, and its virtual points keep the site’s Emergency slot. A live edit of the table moves the claims of a virtual array in the ledger only; the order is kept, so the resolved value and the device do not change.

The write model is recorded on the allow list, beside “commandable as read” (driver-binding.md). Every inspect compares it with what the device shows. A mismatch, such as a BACnet value object that gains a Priority\_Array after a firmware change or a binding moved to a property without one, refuses every write to the point, a person’s included, and lists its claims for a person; the point must be allow-listed again, which chooses the array kind and the relinquish default afresh. A published binding change resets both, as it resets qualification.

#### The node’s values

A virtual array writes only over a value the node put there. The node’s values on a point are a set, stored in the ledger with the intent before any claim is written to the device, and kept across a restart, as v0.1 already keeps them for a BACnet slot. What an end writes is a lower claim’s value or the relinquish default, which the ledger has already. So a start that finds that value takes it for the node’s, also when the end itself was not stored yet, unless the device rounds it (“What a start does with each claim”):

- the value the device reported after the node’s last confirmed write, so a device that rounds or clamps does not defeat the check;
- the value sent;
- every value sent while a request may still be on its way, until the second look that ends an unconfirmed write.

Before the node’s first write the set holds the value read when the point was last confirmed by a person: at the allow list, or when a person adopted an outside value. On a point that follows another writer, a followed value replaces the set, so the node may write over it (below). While any write to a virtual point is unconfirmed, no other value is written to the point, since one register is every slot. A release or an expiry in that time is recorded at once, and its write follows the second look.

#### Resolve and write

When the resolved value changes, the driver writes it, only if the device still holds one of the node’s values, with the point’s deadband and minimum interval and a read back. A point is exactly the registers or bits it writes: a block write that touches a register off the allow list is refused, packed bits are written with a mask write and compared bit by bit, a Sparkplug value counts as the node’s until the echoed data message or a timeout, and a KNX group read answers for one device of many, so its read back is best effort and the inspect call says so.

On a binary or multistate virtual point every write, including one caused by a release, an expiry, a stop switch or a person’s Emergency claim, waits for the point’s minimum interval since the last write. That delay is on purpose: it is what slot 6 of a BACnet binary object does for a device, and it protects the equipment. The interval is above zero for such points (a candidate of 2 minutes, a per-point setting, unmeasured). The release itself is recorded at once and is never refused; only its device write is paced. The node-run minimum on and off time at slot 6 comes after the first release (below).

#### Outside values

When the device holds a value that is not one of the node’s values, the node writes nothing to the point and raises the “outside override seen” event (AIO-10). It never fights another writer.

- **While a claim is in control.** In control shows “outside Kelva”, with the first-seen time. A new claim, a renewal or a change of value is recorded and reported as shadowed, with “outside” in place of the level and slot in control (the ledger stores no slot for it); nothing is written. A release is recorded; nothing is written. A standing claim of a sequence, demand or a schedule follows the contested rule of “When a standing claim finds its slot changed”: the point is marked contested, an alarm is raised and the sequence’s output stays in shadow for that point. On a shared point, any outside value seen while a claim held the point means that, when the last claim ends, nothing is written, even if the outside value ended in between: the point stays with the other writer, and the relinquish default follows what the device then holds.
- **After a restart of the device.** A point may declare a power-up value on the allow list: the value the device takes when it starts. Where the driver can tell that the device restarted (a Sparkplug birth message, whose values are the device’s own; a device that was down and came back) and the device then holds the declared power-up value, the node treats it like an empty slot after a device restart: it writes again, paced, and stops after five losses in a row, as the standing claim table says. On a shared point with an empty array a power-up value is never followed. With no power-up value declared, a value after a restart is an outside value like any other. So the allow list asks for the power-up value on every virtual point that automation may write, and says where it is missing. After a start of the node nobody can tell whether the device restarted meanwhile, and “What a start does with each claim” takes the declared power-up value like an empty slot (AIO-1284).
- **While the array is empty.** On a point that follows another writer (below) the change moves the relinquish default and raises no event, if the value passes the checks of a followed value (below); otherwise it is an outside value and the event is raised. On a point with a fixed default the “outside override seen” event is raised once per change, never as a repeating alarm, and offers a person the choice to mark the point shared, as a recorded configured value act.
- **The way out.** The outside value ends when the device again holds one of the node’s values. A person with the Overwrite another writer right may take it over: the node writes its resolved value, audited, as it overwrites another writer’s slot on BACnet. A person may adopt it with the configured value act: it becomes the relinquish default and the node’s set. Automation and agents never take over.
- **Where it shows.** The override register lists an outside value as an outside override, with its first-seen time, like another writer’s slot on BACnet. For fault rules that look for manual overrides an outside value is offered as an override beside the slots; the fault detection note’s AHU-0027 amendment says so, and the library rule’s inputs are asked for under library #309.

#### The relinquish default

- **Set at the allow list.** It is seeded from a read of good quality and in date, which must pass the point’s limits and unit like a claim value; otherwise the person types one. Joining the allow list writes nothing to the device: the default is first written when a claim ends.
- **Fixed or following.** Decided by the owner on 2026-12-20 (AIO-780, question 4): on a point that another writer also writes, the relinquish default follows that writer. A point is shared only by a person’s recorded act: at the allow list, where the node proposes it at a site with a BMS that writes the point (bms-coexistence.md), or later with the configured value act, which the outside override event offers. Nothing switches a point on its own. While no node claim is in control and no node write is on its way, a change on the device sets the relinquish default to that value, recorded as followed, and the followed value replaces the node’s values. A value is followed only if it passes the same checks as a seeded default: good quality, in date, not marked questionable by the plausibility check, and inside the point’s limits in the point’s unit, like a claim value. A value that fails is not followed: the relinquish default keeps its last followed value, the device value is marked an outside value and “outside override seen” is raised with the check it failed, so the node never later writes a value it has not checked (threat-model.md, B21; AIO-816). When the last claim ends the node writes the followed value, only if the device still holds one of the node’s values, no outside value was seen during the claims (above), and the followed value still passes the point’s limits as they are then; a value that no longer passes is not written, the point is “left at” what the device holds and the event is raised with the check it failed. Every other point keeps a fixed default.
- **Changed by an act.** The relinquish default is an operated field, changed only by the configured value act (AIO-293): its own right, held by Engineer and up by default, never by an agent, with Write on the point as well, a reason, a read before and after, and an audit record. Following another writer on a shared point is the one change made without the act, and each followed value is recorded. Marking a point shared or fixed is a configured value act too. A publish or a revert of configuration never writes the device.
- **Writes are ledger entries.** Writing the relinquish default to a device is a ledger entry of its own kind. For a release, an expiry or a stop it is in the same change as the end of the last claim, and waits for the disk no longer than that end does (“Rules for every protocol”, Intent first). For the act that changes the default while the array is empty it is committed with the act, before the device is touched, and written at once after that.
- **No relinquish default.** A person may choose none. Then, when the last claim ends, nothing is written and the point shows “left at V by cl\_…” in the register and in In control until a person acts. Because nothing would end the node’s value on the equipment, an agent may not claim such a point, and automation may claim it only where the point’s behaviour on loss is Hold or Safe value. A binding that asks for the value beneath, with no lower claim and no default, gets unknown and its input gate holds; a Request on such a point is refused. The site’s risk page lists the point. If the act sets the default to none while an agent claim stands, the agent claim is released at once, as at Stop agents, and the node writes nothing; automation claims stand only where behaviour on loss is Hold or Safe value, and are released otherwise.
- On a device array the node never writes Relinquish\_Default in the first release.

#### Start-up for a virtual array

1. Rebuild the array and the node’s set from the ledger.
2. Read the device, by the look that counts (“What a start does with each claim”).
3. Decide the claims by that section and by steps 2 and 3 of “Leases across a restart”. Claims below the one that the device shows were never written and stay. During the wait for a trusted clock nothing is written to the point; a person’s new claim is recorded and its write waits with the rest.
4. On a shared point with an empty array, a changed value on the device is followed, not marked outside, unless it is the declared power-up value after a restart or it fails the checks of a followed value. Otherwise a start writes only for five reasons: a claim that the device shows has ended, the source of a claim asks for a value, a safe value is due, a claim was not sent yet, or the array is empty and the device still shows an older default. It then writes the new resolved value, or the relinquish default when the array is empty, only if the device holds one of the node’s values or the declared power-up value; else it marks an outside value. When no claim is left and the device shows its power-up value, the default is not written. A device that holds one of the node’s values while the array is empty and has no default is “left at”, listed for a person, as step 4 lists an orphan slot.

After a restore or a rollback an outside value is expected on any point changed since the backup; it is listed, and the event says why.

#### Later, and unchanged

- Slot 6 stays reserved. A minimum on and off time for binary points on virtual arrays, run by the node at slot 6 as Clause 19.2.3 describes for a device, is a per-point allow-list field after the first release, off by default; switching it off is a looser change.
- The hard stop is unchanged: a node that dies leaves the last value it wrote on the device, so device-side fallbacks stay the mitigation.

A slot number reads the same on every point: “Operator, slot 8” on a Modbus setpoint means what it means on a BACnet one. Code, grants and rights still name levels, never numbers.

## The arbiter and the per-site level table

The node ranks writers by named levels and keeps numbers at the protocol edge. Code and grants say “Operator” or “Agent”; only the site table says 8 or 12. That is what makes live editing safe: changing a number moves claims, it does not change who may do what.

### The levels

| Level | Who holds it | Candidate default slot (the BACnet priority) | Note |
| --- | --- | --- | --- |
| Emergency | A person at the site with the Emergency right | 7 | Never an agent, never a remote session. Decided 2026-12-19: 7, so it never replaces or clears a device’s interlock at 5 or its minimum on and off at 6; 5 only per device, after the slot survey shows it unused |
| Operator | People: manual and timed overrides | 8 | The standard’s manual operator level |
| Demand | Demand response sequences acting on the demand state | 10 | Below the operator, above all other automation |
| Agent | Agents at autonomy level 3 | 12 | Above the sequence it adjusts, below demand |
| Request | Occupant request actions, always with an end: a fixed duration for an adjustment, the end asked for within the type’s limits for after-hours air | 13 | Decided 2026-12-19 (AIO-159): below Agent, above Sequence. Demand and people beat it; it beats sequences and schedules |
| Sequence | Deployed supervisory sequences | 14 |  |
| Schedule | Schedules that write a point directly | 15 |  |

Priorities 1 and 2 (life safety) and 6 (minimum on and off, which the device itself uses) are never written by the node and cannot be assigned in the table. Priority 5 (critical equipment control) is not in the site table; a site may map Emergency to it on each device whose slot survey shows slot 5 unused there, and the node widens its write policy for those devices alone (owner, 2026-12-19). Priority 16 cannot be assigned either, because a write with no priority lands there on a commandable object, so it is the slot most likely to hold someone else’s value (AIO-819).

The numbers are a candidate for the standard default, drawn from the two archived designs. Decided by the owner on 2026-12-19: a new site starts from this table, and writes stay off until a person confirms or edits it for the site. The table gives each level its slot on every priority array, device or virtual, not only on BACnet (AIO-780).

### Rules the table must always satisfy

The node refuses any edit that breaks one of these, at commissioning and live:

- The order of the levels is kept: Emergency is the strongest number, then Operator, Demand, Agent, Request, Sequence, Schedule.
- Every level has its own number. Two levels never share a slot.
- 1, 2, 5, 6 and 16 are not assignable in the site table.
- Emergency may be mapped to 5 per device, on each device whose slot survey shows slot 5 unused, and only Emergency. A device mapping never changes the slot of a virtual point on that device.

So a configuration that puts agents, requests or demand at or above the operator cannot be saved.

### Editing the table live

An edit is planned before it is applied. The plan lists every held claim that would move. Applying it needs the administrator right with a fresh sign-in. For each held claim on a device array the node writes the value at the new slot, reads it back, then releases the old slot, so the point never drops to its default in between. A claim on a virtual array moves in the ledger only and nothing is written, since its order and resolved value do not change. The move is paced, its progress is saved so a restart continues it, and it is audited as one change with a count.

### Two writers at one level

| Level | Rule |
| --- | --- |
| Emergency, Operator | A later person replaces an earlier one. Both are audited and the register shows the current owner |
| Agent | The first agent holds the point. A second is refused and told who holds it and until when |
| Demand, Sequence | One active deployment per point per level. A shadow holds no claim and does not count. A conflict is refused at promotion, which names the deployment it replaces, not at run time (AIO-31, AIO-913) |
| Schedule | One schedule per point, a field schedule that references the point included. A conflict is refused when the schedule is saved or published, naming both schedules (schedules-calendars.md, “One schedule per point”), not at run time |

Request level, decided by the owner on 2026-12-19 (AIO-159): one Request claim per point, held by the request service. For adjustments such as too warm and too cold, the latest accepted request replaces the earlier one and restarts its duration. Its bound is measured from the value beneath (the sequence or schedule value), so requests never stack. An opposite request cancels the one in place and the point returns to the value beneath. In both cases the earlier request ends with the cause `superseded` ([after-hours-requests.md](after-hours-requests.md)). The bound needs no binding: the request service reads the array beneath the level once, at the submit (AIO-994), and refuses with `request_value_unknown` when it cannot. When the value beneath moves while the adjustment is in place, a schedule boundary among the reasons, and what the adjustment wrote is then further from it than the bound, the adjustment ends with `value_moved` and the point returns to the value beneath. The node's own lower claims tell the service at once; another writer's lower slot is seen at its next read. The adjustment is ended and not moved, because an end needs no new authority. The rate limit per space stops a point from being pushed back and forth; a rate per occupant reference may be added to it, but rests on text the app chooses.

After-hours requests combine differently: every accepted one is kept, and the air runs until the latest of their ends (owner, 2026-12-21, AIO-159). A later request with an earlier end leaves the end where it is. The rule holds for after-hours requests only ([api-agent-interface.md](api-agent-interface.md), “Kinds of request type”). What follows from it is the design lead’s call (2026-12-21):

- **One claim.** The point still carries one Request claim, held by the request service, with the kept requests behind it. Cancelling one request moves the claim’s end to the latest one left, and cancelling the last releases the claim.
- **The two kinds never meet on a point.** A request type is refused when it is saved if it could command a point that a type of the other kind commands. The save compares the lists as they resolve against the revision the draft is based on. The publish resolves them again and is refused on a shared point, and a submit that would still bring both kinds to one point is refused. So a “too warm” never replaces or cancels a tenant’s after-hours air.
- **Requests end with their claim.** When the Request claim ends for any reason other than its own end or a cancel, every request behind it ends at the same moment, each with a status that names the cause. That covers Stop automation, the point’s behaviour on loss, a planned shutdown, a restore or rollback, and another writer taking the slot. It holds for adjustments too. A request that commands several points ends on that point only, and ends as a whole once it has no whole air path left: a unit that feeds the space, with every air handler commanded for it. Each end this note defines for a Request claim has one cause in that note’s list, and a new one is added there with it. For an adjustment on a point whose behaviour on loss is Hold, the value stays but the request is over; an after-hours type is not offered on such a point ([after-hours-requests.md](after-hours-requests.md)).
- **Nothing brings them back.** Resetting Stop automation, a start of the node and a restored ledger never revive an ended request or place a claim from one. The occupant’s app asks again. The first start on a restored, rolled-back or returned store ends every request in it that is not already ended, waiting ones included, before Stop automation can be reset, because that store does not know what was cancelled since.
- **Losing access ends none.** A request keeps its times when the app that sent it is disabled or its grant ends early (owner, 2026-12-21). The claim is the request service’s, and staff may end what the app booked ([after-hours-requests.md](after-hours-requests.md), “Cancelling and ending”).
- **Never an agent.** No agent submits, cancels or ends an occupant request, so no Request claim stands behind an agent and Stop agents has none to release ([api-agent-interface.md](api-agent-interface.md), “Operations and callers”).

### How levels reach a BACnet device

Decided by the owner on 2026-12-19: **mirror.** Each active level on a point is written to its own slot in the device’s priority array, on change. The device then arbitrates exactly as BACnet intends, between the node’s levels and against anyone else’s writes. When an operator override ends, one release is enough and the sequence value beneath it takes over at once, with no gap.

The alternative is to resolve inside the node and write only the winner. It costs fewer device writes while an override is active. It loses the instant fallback: if someone clears the node’s override from another front end, the point drops to its relinquish default until the node notices. It was not chosen.

Mirroring is kept cheap by writing only on change, with a minimum interval and a deadband per point, and by sending only the latest value when a device lane is busy.

### Plain points

A Modbus register or a BACnet property with no priority array has no slots on the device. The node keeps a virtual array for it (“One priority array for every point”), resolves it as a device would and writes only the result. It is the only arbiter such a point has, and it cannot stop another master writing the same register. That shows up as an outside value over the array, which is reported, not hidden.

### Other writers on the same device

- **Before writing a slot, read the array.** If the slot holds a value the node has no claim for, the write is refused as “held by another writer”. A person with the Overwrite another writer right may overwrite it, and that is audited, except a slot a field schedule holds, which nobody takes over (schedules-calendars.md, “The slot a field schedule writes”). Automation and agents never can.
- **After writing, read the array.** If a stronger slot holds a value, the claim is held but reported as shadowed, with the priority that is in control.
- **While a claim is held, keep looking.** The array is read again on a slow cycle and on any change of value, so an override made at the building’s own front end shows up within about a minute.

Two limits are stated plainly. BACnet has no compare-and-set, so another writer can still land between the node’s read and its write, a window of tens of milliseconds. And on a device without the value source properties, a foreign write of the same value at the same priority looks like the node’s own. Separate slots per level, short leases and the read before write keep both rare.

### When a standing claim finds its slot changed

A person’s or an agent’s claim that goes missing is reported as lost and never written again; the caller decides. So is a Request claim: the requests behind it end there, and the app may ask again. A sequence is different because it writes every cycle. Decided by the owner on 2026-12-19, the rule for Demand, Sequence and Schedule claims:

| The slot now holds | Likely cause | Action |
| --- | --- | --- |
| Nothing | The device restarted and cleared its array | Write again, paced, with a growing wait. After five losses in a row, stop, mark the point contested and raise an alarm. Only while the node runs: after a start, “What a start does with each claim” decides |
| A different value | Another writer writes this slot | Do not write. Mark the point contested, raise an alarm, and keep the sequence’s output in shadow for that point until a person resolves it |

The node never fights another writer.

After a start the cause can also be the node itself: it had just released the slot, and the end was not on the disk yet. So “What a start does with each claim” has a rule of its own.

## Rights: Read, Write and Invoke

Three rights are granted separately, and nothing is granted by default.

| Right | Allows | Example |
| --- | --- | --- |
| Read | See a point’s value, its claims and its audit trail | A data specialist trends a valve position |
| Write | Place or release a claim on a point, up to a named level | An operator overrides a setpoint for two hours |
| Invoke | Run a named action whose effect and limits the node defines | An occupant asks for one more degree for two hours |

Invoke without Write is the point of the split. An occupant request, “release every override on this air handler”, the stop switch and a commissioning test write are all actions. An action that releases runs as a release of a list of claims, without a plan and never through `actions.commit` ([api-agent-interface.md](api-agent-interface.md), “Changes: plan, commit and propose”; amended 2026-12-22, AIO-1055). The holder can run the action and cannot write the points it touches. The action’s own definition sets its bounds, and says whether an agent may run it, propose it or neither; neither is the default ([agent-tools.md](agent-tools.md), “Named actions”).

### What a grant contains

A grant gives a principal a role or a right, for a scope, and for Write up to a level ceiling:

- **Scope:** the site, an equipment class, one piece of equipment, or a point role within a class, such as “supply air temperature setpoint on air handlers”.
- **Right:** Read, Write or Invoke.
- **Level ceiling**, for Write: the strongest level the writer may use.
- **Bounds**, for automation and agents: see the next sections.
- **Sponsor and expiry**, for agents: the person who granted it and when it lapses.

Scopes come from the site model (AIO-9), so a grant follows equipment as points are added.

### Two gates before any grant counts

1. **The allow list.** A discovered point is read-only. It becomes commandable when a person with Administer access adds it to the site’s allow list, as an authority change with a fresh sign-in ([configuration-identity.md](configuration-identity.md), change classes; amended 2026-12-20, AIO-548), with its limits and its behaviour on loss.
2. **Qualification.** Before a sequence, a schedule or an agent may command a point, a person runs a test write on site: command, read back, release, read back. People with Write may command an unqualified point, since that is how the test is made. The owner decided on 2026-12-19 that qualification is required. Decided by the owner on 2026-12-19 (AIO-185): before automation or an agent drives a direct output that has a feedback point, the test write must also show the physical effect on that feedback point; where no feedback point exists, recorded commissioning evidence stands in. That evidence is the on-site observation in the test write's own record, received by the node while the step it names was open; one that arrives later is a note and qualifies nothing, and neither does a sensor check ([engineering-commissioning.md](engineering-commissioning.md); AIO-929, AIO-935). Node-held points are exempt from the test write, since there is no device to test. Decided by the owner on 2026-12-20 (AIO-409): a published binding change that changes a point’s target device or object returns it to unqualified, so automation and agents wait for a new test write while people with Write can still command it; a new network address for the same device instance and object keeps the qualification.

Until v0.6 Command closes, every write to a device that is not on loopback is refused, with no switch, whatever the allow list and qualification say (owner, 2026-12-20; AIO-536 builds it, AIO-526 lifts it).

This is the opposite of VOLTTRON, where any authenticated agent can command any device unless an administrator switches protection on.

### The Emergency level is local only

The strongest level the node writes cannot be used from a remote session or by an agent. Decided by the owner on 2026-12-19, local means: a signed-in person whose session reaches the node on the site network or at its console, not through the site link, a relay or any other remote road (remote-administration.md). A remote engineer keeps the Operator level and both stop switches.

### Rules no grant can override

- No writer can raise its own level, edit its own limits or approve its own proposal.
- A change to grants, limits or the level table is itself an audited action that needs the administrator right and a fresh sign-in.
- Rights are readable: any writer can ask what it may do on this site before it tries. Every right that any note names is listed in one rights register, owned by the permission issue (AIO-113), with the note that defines it, its default roles and whether an agent may hold it.

## Timed overrides and the override register

A person’s command is a claim like any other, so it has an owner, a reason and an end.

- **Owner.** The signed-in person. The override belongs to the person, not to the browser session, so it continues after they sign out.
- **Reason.** Required. A short pick list (testing, comfort complaint, maintenance, equipment fault, other) plus free text.
- **Expiry.** Required. Decided by the owner on 2026-12-19: a default of 4 hours, a ceiling per role (7 days for an operator), and a separate right for “until released”. An override with no end date carries a review date and is flagged in the register. The durations are site settings.
- **Release.** One step, from wherever the override is shown. Release follows the checked procedure in “How writes end”.

An override that nobody remembers to release is the failure this guards against. Making the end date required, with a deliberate route to “until released”, is the main behaviour change this note asks of operators. A permanent setpoint change has no path of its own: a node-held point’s default is an operated field, changed by a person with a recorded act, and a device setpoint changes through an override or an until-released override. Writing Relinquish\_Default stays out of the first release.

### The register

One list answers “what is not running on its sequence, and why”. It shows every claim above the Sequence level, plus overrides the node did not make.

| Column | Content |
| --- | --- |
| Point and equipment | From the site model |
| Value | The commanded value and the present value |
| Level and state | In control, or shadowed by a stronger level |
| Owner | The person, agent or service; “outside Kelva at slot N” on a device array, or “outside Kelva” with no number on a virtual array; or the field schedule, observed or managed, that holds the slot |
| Reason | As given |
| Since and until | Start time and expiry |
| Action | Release, extend, or take over, as the viewer’s rights allow. A slot a field schedule holds offers no takeover: edit a managed schedule, or for an observed one claim at another level |

**Overrides made elsewhere.** The node reads the full priority array of commandable points on a slow cycle and the overridden status flag with every sample. A value at a slot the node holds no claim for is listed as an outside override with the time it was first seen, unless a field schedule holds that slot (its references name the point and its Priority\_For\_Writing is the slot), when it is listed as that schedule. That gives “in hand since Tuesday” a start time even when the override was made at the building’s own front end or BMS. The node can show these and cannot release them unless a person takes them over.

**Expiry is enforced by the node.** When an override ends the node releases it and records the release. A warning event is raised before a long override expires, so the owner can extend it.

## Bounds for automation and agents

Limits are enforced by the node on the deterministic side. An agent never polices itself. The same checks apply to sequence writes, so a faulty sequence is caught by the same gate as a faulty agent.

### What an agent grant fixes

| Bound | Meaning | Example |
| --- | --- | --- |
| Scope | Equipment class and point role | Supply air temperature setpoint on air handlers |
| Value limits | Absolute minimum and maximum, and the largest distance from the sequence’s own value | 52 to 65 °F, and within 2 °F of the sequence |
| Rate of change | Largest step per write and per hour | 1 °F per write, 3 °F per hour |
| Write budget | Device writes per point and per agent per hour | 6 per point per hour |
| Lease | Required on every write, with a ceiling | At most 60 minutes |
| Level | Agent only |  |
| Autonomy | The level from the AI-optional note, 0 to 4 | Level 3 to write |

A value outside the limits is refused, not clamped. The refusal states the allowed range. Clamping would hide from the agent, and from the audit record, that it asked for something it may not have. Every limit is stored in the point’s own unit, with the unit recorded; display units convert only at the API and the workspace.

Budgets count real device writes, not requests. Because the node writes only on change, a renewal that repeats the same value costs nothing. Releases are exempt from every budget and are paced instead, so a mass release cannot flood a serial trunk.

### Points that agents keep off

The owner decided on 2026-12-19 that a shipped list of point roles is off limits to every agent grant: freeze protection, high and low static limits, smoke and fire interlocks, lab and clinic pressurization, refrigerant safety ([threat-model.md](threat-model.md), question 4). A list by class is needed and is not enough. Brick gives a smoke damper’s command the same class as any other damper’s, a unit may carry only a general class such as `Equipment`, a site type says nothing to the list, and a class can be corrected later. In each case a point would be off the list with nobody told. So the owner decided on 2026-12-24 that **every point starts closed to agents until an Administrator opens it**, whatever its class. That replaces the part of the first decision by which a grant covered every point off the list. The list stays.

**One rule covers every way round it.** A point is open only while one stored act of an Administrator says so, for exactly what that person saw. Nothing else opens a point, and whatever changes what the person saw takes the opening out for good (design lead, 2026-12-24).

**What opens a point**

- One operation of its own, from v0.11, writes the field `agents` of an allow list entry. It takes Administer access, a fresh sign-in, and a set of points shown point by point. The page asks whether the point, or what it belongs to, protects people, the building or a machine. “Not sure” leaves it closed.
- Closed is the absence of the field. A new entry has none, one for a point that comes back to the allow list included.
- No draft, bulk edit, sheet, file, template, pack or import can write the field, and an apply names each opening that its file holds and leaves it out.
- A point whose role is on the list cannot be opened. The entry must first come off the list, by the owner’s rule: an Administrator, a fresh sign-in and a reason. That opens nothing by itself.
- A point without an accepted class or owner cannot be opened, and neither can one whose owner has no accepted class. Where the class of either is general, the point is opened alone, never in a set, and with a reason. A class is general when it is `Point`, `Command`, `Setpoint` or `Equipment`, or when a class with a role on the list is a kind of it. An owner may be a unit, a space or a group.
- A site may put one of its types on the list. No type takes a point off it.

**What an opening is for.** It holds the point’s classes and type; its owner, with that one’s classes and type; the device, the object and the property that the point writes; and the points that the running programs can move from it, through however many programs. The page shows them all, the last as “this also moves”.

**What closes a point.** A revision that changes any of these takes the field out in the same revision, and so does an entry that joins the list, by hand or with an update. The plan names each point that closes. Changing it back does not open it again. Three things are no change: a new address for the same device and object, a class that a vocabulary pack only renames, and a program that stops. A program in shadow moves nothing, so its start and its end close no point. A replaced device closes its points when a person confirms it, as it takes their test writes ([driver-binding.md](driver-binding.md), “Replaced and moved devices”). The check at each command also compares the opening with the revision that runs, so an opening that was left in by mistake does not count.

**A second copy never opens one.** A rollback and an older draft leave the field out ([configuration-identity.md](configuration-identity.md), “Rollback”). After a restore, a return or a rollback of an update, a point is open only where both stores have the same opening. On a clean box, for a copy, and where the replaced store cannot be read, every point is closed; the review after the restore lists what the bundle had open, and an Administrator opens it again.

**The check goes with the cause, not with the level.** A claim made because an agent acted is held to this at whatever level and by whatever service it is made. So an agent is refused:

- a command, a proposal of one, a tuning input, and a named action, for each point that it would command;
- a one-off change of a schedule, as a whole, when a target of the schedule or of one that follows it is closed. When a target closes later, or a closed one joins, the one-off changes that agents made there are taken out, as Stop agents does;
- a renewal, once command authority runs the revision that closed the point.

Releasing its own claim always passes. Other proposals, such as a schedule edit or a promotion, become the act of the person who approves them, and the plan that this person sees names each closed point that they would move. A program that a person promoted is that person’s act too. The refusal says “off limits to agents”, and whether the list, a missing opening or a changed fact is the cause.

**An agent’s claim on a point that closes.** The next command is refused at once. The claim itself ends with its lease, at most 60 minutes later, as after the end of a grant. The plan lists such claims and offers to release them at once, with the choice set to yes. Closing a point is also an act that only takes authority away, so no publish that is held up delays it ([configuration-identity.md](configuration-identity.md), “Acts that only take authority away”).

**What stays with people** is the answer itself. A person who opens a smoke damper as an ordinary damper is stopped by nothing but the question, and a controller that somebody programs anew under the same object numbers looks the same to the node.

**Tests the build owes:** a closed point under a grant for the whole site; a role on the list; an entry that leaves the list; a point that is bound to another object of the same class; a class changed and changed back; a point that moves to another unit; a point that leaves the allow list and returns; a rollback; a restore of a bundle from before the closing, on the same box and on a clean one; a file, a sheet and a pack that hold an opening; a one-off change where only a following schedule has a closed target; a program that begins to move a closed point from an open one; a named action over an open and a closed point; the release of a claim on a closed point.

### Leases

Every agent write carries a lease that the node enforces locally. The agent renews it while it is alive and working. If the agent, its model or the network goes away, the lease runs out and the node releases the point to the level beneath. No message from the agent is needed for that.

A renewal is its own operation, `commands.renew`: the caller’s own live claims, no value, judged by the same checks as a write (steps 2 to 4), and refused without ending the claim early. One journal entry per call covers its claims, old and new ends and refusals, and commits with the new ends before the call answers; if storage fails the renewal is refused and every claim keeps its present end ([agent-tools.md](agent-tools.md), “Renewing a lease”; AIO-932).

### Dry run

A dry run calls the same decision function as a real write, on a snapshot of the ledger and the device’s priority array. It returns:

- the outcome it would have: applied, shadowed by a named level, or refused with a code;
- every limit that applied and how close the value is to it;
- the present value the point would then have;
- a plan token.

A commit that presents the token is refused if the state has moved since the plan was made. Shadow mode for sequences uses the same call: the request is flagged, the result is stored, and nothing reaches a driver.

### The stop switches

Decided by the owner on 2026-12-19: two switches, both on every local page.

| Switch | Effect | Who may trip it | Who may reset it |
| --- | --- | --- | --- |
| Stop agents | Sets every agent to autonomy level 0, releases all Agent claims, and at once removes the schedule one-off changes agents made, listing what it removed (decided 2026-12-19): the journal has one entry for each, and the list is a read of them by their group id. Withdraws agents’ open proposals (owner, 2026-12-21, [agent-tools.md](agent-tools.md)), and ends their remarks and look-agains ([assistant-and-operator.md](assistant-and-operator.md)) | Anyone with Trip Stop agents: Operator and up, and Security administrator | Administrator, fresh sign-in |
| Stop automation | Also releases Demand, Request, Sequence and Schedule claims and refuses new ones (Request included by owner decision 2026-12-19, AIO-159). Field controllers run on their own logic. People can still command and release | Anyone with Trip Stop automation: Operator and up | Administrator, fresh sign-in |

The bar to stop is low on purpose and the bar to restart is high. The state survives a restart: a reboot never re-enables writes. It also survives a return, a rollback and a restore, which put an older store in place ([node-updater.md](node-updater.md), “A tripped stop switch stays tripped”; AIO-1093). While such a return, rollback or restore has a step to do, its carry-over file is there and a reset of either switch is refused with `stop_carry_over_pending`; the refusal says that the step comes first. Releases are paced, and their progress is saved. A point whose behaviour on loss is Hold keeps its value on a stop, as on any other loss; there is no separate hold-on-stop flag. Resetting Stop automation first shows a dry-run plan of the claims it will re-assert, and the node re-asserts them paced, within a write budget per network. Request claims are never among them: the requests behind them ended with the stop (“Two writers at one level”).

**A late reset and a late trip** (design lead, 2026-12-23, AIO-183). A request can hang and come free long after somebody has given it up.

- A reset names the trip that the person saw. It is refused when the switch was tripped again since, whatever way it comes. Otherwise automation would start again after somebody had stopped it.
- A late trip always counts, also after a reset, because a check could drop a stop that nobody else saw. It is recorded with the time it was asked for and the time it came, which explain a second stop. It takes a key: one whose key was taken already is the same trip and does nothing.

**A stop that the store did not take** (design lead, 2026-12-22, AIO-1094). A stop holds from memory and never waits for the store, so a crash before the store has it would lose it, and automation would run again with no reset. So the node also keeps the state of both switches in `health.json` in its run directory, which outlives the process.

- A trip is written to the file before the person gets the answer, a reset only after the store has it. If the file cannot be written, it is removed. The trip never waits for the file and is never refused because of it.
- Each start reads the store's rows and the file before anything writes. A switch is tripped when either says so. Where neither can be read, it counts as tripped. A file that is missing, damaged or from an earlier boot counts as one that cannot be read, so the store's row decides then. A start that has not read the switches from its store leaves what the file says.
- A trip that only the file has goes into the store with the first change of the start, with who tripped it and when, and the start does everything the trip does before anything else writes.
- The answer to a trip says when the store did not take it, and where the file did not either, that the stop holds until the node restarts. A loss of power clears the file, so a trip that the store had not taken by then is lost.

### An agent that misbehaves

Repeated refusals in a short window suspend the agent to observe only, and a person restores it. The threshold is a site setting. A write budget breach counts as a refusal; an answer about call rate, a proposal, note or job limit, a moved state or load, and a refused renewal, do not ([agent-tools.md](agent-tools.md), “Suspension”). Related rules that belong to the agent interface note (AIO-18): a tool call that reads untrusted text cannot also write, and a write tool states its limits in its schema.

## How writes end

A write that cannot be ended cleanly should not be started. The archived designs spent more decisions on how a write ends than on how it starts, and this section keeps their conclusions.

### By kind of point

| Point | Ending a claim | If it cannot be confirmed |
| --- | --- | --- |
| BACnet commandable object | Read the slot. Write NULL only if it still holds the value the device reported after the node’s write. Read back to confirm it is empty | Retry with a growing wait. After 24 hours mark the claim abandoned, raise an alarm and keep it listed for a person |
| BACnet slot that now holds another value | Do not write. End the claim and record that another writer replaced it | Nothing to retry |
| A point with a virtual array | Remove the claim from the virtual array. The next slot, or the relinquish default, becomes the resolved value, and the node writes it only if the device still holds one of the node’s values, paced by the point’s minimum interval on a binary or multistate point. With no relinquish default nothing is written and the point is “left at” its value | If someone changed it, write nothing and mark the outside value (“Outside values”) |
| Haystack writable point | Write null at the node’s level on the remote server, then read the write array back | As for BACnet. Detail belongs to AIO-8 |

The comparison uses the value the device reported after the write, so a device that rounds or clamps does not defeat it. The value that was sent counts as the node’s beside it, because a value of the node that stays on the equipment is worse than the release of the same value of somebody else. When the read after the write gets lost, the first read that succeeds counts in its place, for as long as a request may be on its way and the device was not lost. Later nobody can tell a rounded number from another writer’s: the claim ends, and the slot is listed for a person.

The 24 hours count on the boot clock, never the civil clock, and survive a restart (AIO-607): the claim stores how long its end has been under way, with the boot id and boot-clock reading at which that was last counted, at each try and about every 10 minutes while nothing tries, but not while the disk fails; a start in the same boot counts on from that reading, the time the node was down included, and a start in a new boot counts on from the stored time, so what came after that reading (about 10 minutes, more after a disk failure) and while the machine was off is lost, never added: the mark comes late, never early.

### Rules for every protocol

- **Intent first.** The claim is committed before the device is touched. The end of a claim, a person’s release included, is handed to the store before the release is sent and before the device is asked for anything new, however many requests wait. When the disk answers in time, the end is stored by then (build lead, 2026-12-20; built so in v0.1). A slow or failing disk holds no release up for longer than [`supervision-recovery.md`](supervision-recovery.md) says (“A core write that has to wait”), and a crash can then forget that end. The next start then finds the claim still in force, and “What a start does with each claim” decides. Where this note says that a release or an expiry is recorded at once, it means this: the ledger has it in memory and hands it to the store, and nothing waits for the disk beyond that limit (corrected 2026-12-26, AIO-1280).
- **No replay after a timeout.** A write that timed out may have been applied. The node reads the point first and then decides. Both driver libraries refuse to resend a timed-out write. rusty-modbus can resend one that the device refused as busy; the node turns that off ([driver-binding.md](driver-binding.md), “Modbus”), because every write on the wire is one that the node decided to send.
- **A write with no answer is unconfirmed, not failed, at first.** When the slot still looks as before, the write may still be in a router or a slow device and land later. The node looks once more a little later, and the write fails only if the slot is still unchanged then. Until that second look the claim is unconfirmed, and no other value is written to that slot. A release or an expiry in that time still goes ahead: it is recorded at once and the claim counts as ending. At the second look the node empties the slot if the write landed after all, and only then is the claim over, so a late write never stays in the slot with no claim behind it. The same second look follows a write that the device accepted and that its slot does not show. A NULL with no answer can land late too, so its claim stays ending until that time is over, even when the slot is empty before (build lead, from the claim ledger review, 2026-12-20; built so in v0.1).
- **Four outcomes only:** applied, shadowed, refused, failed. A failed write is rolled back in the ledger, so “failed” always means “not in force”.
- **Write on change.** A renewal that repeats the same value extends the lease and sends nothing, except after a start, for a claim that is in doubt or whose older value the device shows (“What a start does with each claim”).

### Leases across a restart

Claims and their end times are in the ledger, so they survive a restart. **From v0.6 a start first asks whether the store is still in its own box, and whether another node of its site already answers.** In another box, or beside such a node, nothing below happens: no claim is written, ended or released, and none is decided, until an administrator confirms ([configuration-identity.md](configuration-identity.md), “A store that starts in another box”; design lead, 2026-12-26, AIO-1275). Otherwise, on start-up, before the node trusts any claim:

1. Each claim is checked against its device, by the table in “What a start does with each claim” (from v0.6). No claim row is ever deleted. Until then a claim whose write never landed is ended, with the cause “write not confirmed”, and one whose slot holds another value is recorded as replaced.
2. A claim that expired while the node was down is released. In the same boot, which the stored boot id shows, the boot deadline decides exactly. In a new boot the wall-clock end decides, if the claim has one and the clock is trusted now. On a box without a time server that clock may have fallen behind, and the claim is then held longer by as much, usually a minute or two and no more than 30 minutes after a short reboot; one that ran ahead ends it sooner by as much ([units-locale-time.md](units-locale-time.md), “Clock trust and steps”). A claim that was made later than the clock now reads is released, and none gets more time than it was first given. Neither this step nor the next one ends a claim that is in doubt.
3. Where neither can decide, the claim is released: the clock cannot be trusted after the reboot, or the claim has no wall-clock end. Schedule claims are the exception: they follow the schedule service’s decided rule, hold for 60 minutes and then release (AIO-56). One clock trust gate (AIO-83) answers “is the clock trusted” for every service. While it is not, an instance whose gap spans a reboot starts fresh (AIO-7) and demand response treats the clock as “cannot tell” and releases (AIO-58). After a boot the node waits for the first trusted clock before it decides, for at most the time that a site setting gives, 2 minutes by default (decided by the owner, 2026-12-19). During the wait it writes nothing to a slot that holds a claim from before the boot. A person’s release, an end that was decided before the boot, the releases of an orderly stop and every claim of the same boot go ahead, because none needs the time of day (AIO-83). A sync ends the wait, and so does a battery-backed clock that is trusted, at once. The device keeps what it had, so the wait changes nothing at the equipment. **Command authority has a limit of its own:** when it has itself seen the state “waiting” for 10 minutes on the boot clock, it says so in the log, waits no longer and decides by the clock’s state of then, which is not trusted. Otherwise a hang of the one part that watches the clock would keep every such claim on the equipment for as long as the process runs. The 10 minutes are a fixed floor, and the site setting can be 5 minutes at most, so the two never meet (design lead, 2026-12-24, AIO-83). A person’s new write during the wait is a new claim and goes ahead. So does the release of a checkout step whose run lost its witness with the restart, because it needs no clock ([engineering-commissioning.md](engineering-commissioning.md), “The states of a run”); on a virtual array that release is recorded at once and its write waits with the rest, since what comes next depends on claims not decided yet. At the first trusted clock, or at the end of the wait, each claim is decided by these rules. The next section has the clocks.
4. A priority slot that holds a value in the node’s levels, with no claim in the ledger, is an orphan from an earlier install. It is listed for a person and never released automatically. A value that a replaced store has left is no orphan: its claim comes along when the updater puts an older store in place, and is released as one that is ending ([`node-updater.md`](node-updater.md), “The claims of the replaced store”; design lead, 2026-12-26). A slot that a field schedule holds is that schedule’s, not an orphan, and so is a slot the last slot survey recorded for another writer on that point (AIO-818).
5. From v0.6, a claim from before on a point that the allow list no longer has is released, paced. The node may have stopped between the publish that took the point out and the release, and command authority, built from the new list, would see no change. Without an allow list that it can use it releases nothing (“Behaviour on loss, set per point”; design lead, 2026-12-23, AIO-1049). From v0.4 a start also releases a claim whose own point is no longer enabled at the place of the claim ([driver-binding.md](driver-binding.md), “How a changed set of points is taken live”; AIO-1317).

### What a start does with each claim

Design lead, 2026-12-27, AIO-1284, from v0.6. A release does not wait for a slow disk. After a crash the disk can therefore still say “in force” for a claim whose release has reached the device. From the device that looks the same as a controller that has restarted. So a start goes by what the device shows, and by what the source of the claim says.

**The look that counts.** For a point with an open claim nothing is decided and nothing is sent before the first look that is asked for after the driver’s time for a late request, counted from the start (6 s for BACnet by default). A write or a release from before the crash may still land until then. This holds for every open claim, because the disk cannot say which ones need it. A person’s new write to such a point is stored and waits for that look too.

**Not sent yet.** The tables are for claims that were sent, or may have been. The disk says “not sent yet” of a claim from the change that stores it until just before it is sent, or until the node sees that the device has its value already. Such a claim is not lost when the device shows nothing of it: it stands and is sent after the look, by the usual rules for a write. That is so for a person’s Emergency claim that was waiting for the minimum interval, and for a write that waits for the look. If the device does show its value, row 1 counts. An older relinquish default stays stored until the new one has been seen on the device, so a start can tell that the new one is still to be sent.

**The first row that fits counts,** from the strongest claim down, and within a level from the newest. On a binary point the value of a claim is often the default too, and the claim then stands.

| The device shows | Claim of a person, an agent or a request | Demand, Sequence or Schedule claim |
| --- | --- | --- |
| **1. A value of the claim:** as sent, as read back, the safe value where that is the point’s setting, or an older value for as long as the newer one was not seen on the device: one of the claim itself, or that of the claim it replaced | It stands, with the value that is there, and nothing is sent. Steps 2, 3 and 5 above still end it. If the value is that of the claim it replaced, that earlier claim is in force again, with its own end, and the newer one is over as “write not confirmed” | The same. If its source says nothing, the point’s setting counts at the end of the grace, for a Schedule claim after its 60 minutes |
| **2. Nothing of it.** On a device array the slot is empty. On a virtual array it is the value of a weaker claim, the relinquish default, the declared power-up value, or what a write that was never confirmed had found there | It is over as “lost”, or as “write not confirmed”, and nothing is sent | It is **in doubt:** nothing is sent until its source speaks |
| **3. Any other value** | On a device array it is replaced by another writer. On a virtual array it is an outside value; when the device later shows something of rows 1 or 2, that row counts. Nothing is sent | The point is contested. Nothing is sent, no safe value either. On a virtual array a later look can lead to rows 1 or 2 |

A claim whose end is on the disk goes on being released.

Nothing that is found or released at the followed address ends a claim that was written at the configured one, and its values stay the node’s. It is decided when the device answers at its configured address, or when a person publishes the new one. This holds for the table above and for the ending of a claim in “By kind of point” ([driver-binding.md](driver-binding.md), “Replaced and moved devices”).

| The source of a claim in doubt | What happens |
| --- | --- |
| Wants a value, also the same one as before | It is stored and sent |
| Lets go, or does not exist any more | The claim is over, and nothing is sent |
| Has said nothing by the end of the grace, or Stop automation is tripped: setting Release or Hold | The claim is over, and nothing is sent, because there is no value left to hold. Hold still raises its alarm |
| The same, setting Safe value | The safe value is sent |
| Speaks only after that | It makes a new claim, or replaces the safe value |

- **On a virtual array** only the claims that are stronger than what the device shows are in doubt or lost. A claim in doubt is passed over, and the next one counts.
- **What goes to the disk first.** A new claim and a new value do, as always. In the same change go “in doubt”, every end on that point that is not stored yet, and the older values of the claim. Otherwise the new value hides the trace of a release, and a second crash brings the released value back. A release, the relinquish default and the safe value do not wait for the disk. Two things go like a release: a value that the disk already has for its claim, and a claim not sent yet that comes into control because a stronger one ends. What the look decided, and that the claim is being sent, are handed to the disk first, and the value waits for them no longer than a release waits for its own end.
- **A source that is back speaks for each of its claims:** a value, or that it lets go. To stop renewing is silence, and does not let go. A word before the look counts like one after it: at the look the last word decides, a value for as long as its lease runs. It is compared with what the device shows, not with what the disk has.
- **The start-up grace of a claim in doubt** begins when its network opens and lasts until its source has spoken, at most 5 minutes, or the warming limit of the deployment where that is shorter, but never less than the wait for the clock. A longer warming limit does not count here: a point with the setting Safe value would be without it for as long. The setting decides only where there is no word that counts, at the end of the grace or, if the look comes later, at the look. Neither a lease nor the clock ends a claim in doubt.
- **A person is told.** An event lists the overrides of people, agents and requests that were lost, those whose newest value did not arrive, and those that the start sent or brought into control. Each is stored as “not told yet” with what the look decided. The event is stored in the same change that marks its claims as told. The first comes at the end of the grace. What is still untold then, or after a crash, goes into a later event, in this start or the next, so each is told once.
- **The minimum interval** of a binary or multistate virtual point counts from the start of the node. A start that is refused therefore waits for it before it ends ([supervision-recovery.md](supervision-recovery.md), “From v0.6 a refused start releases first”).

**A covered claim that the disk has in force counts** (design lead, 2026-12-27). When the stronger of two overrides on a virtual point ends during a start, the weaker one is sent, although the device says nothing about it, and also before its source has spoken. A person may have released it in the last seconds before the crash, on a slow or failing disk. To call it lost instead would drop a real override, for example one for maintenance, at every start during which a stronger one ends. That needs no fault at all, so it would happen far more often. The event makes the case visible.

**What stays:**

- **An end that left no trace is forgotten.** The release was not sent yet, or the claim was covered or not sent yet itself, or the point has no relinquish default. The claim stands in the list of overrides as before. A covered one can come into control hours later, when the stronger claim ends, and one that was not sent yet is sent after the look. The event names both.
- **A power-up value that nobody declared** is an outside value. After a power cut such a point is contested until a person acts, and gets no safe value.
- **A device that rounds** can show a number that nobody knows: for a default or a weaker claim that it never had before, or for a write that was never read back. That is an outside value or another writer’s. Nothing is sent, and the point is listed.
- **Another writer who writes exactly the default or the declared power-up value** is taken for the node.

Tried with programs that try every state, two of them written by the build lead’s reviewer from the text alone: writes that land late, a second crash, a disk that fails, a clock that is not trusted, a replaced claim, a claim not sent yet, the event and the length of the grace. While the disk works, a released value comes back only for a claim that was covered or not sent yet. On a disk that fails it can also be one that had been sent, if the disk took neither that it was sent nor its end.

### Which clock a lease runs on

The boot clock, always (decided 2026-12-19, design lead; AIO-71, AIO-405). It is the monotonic clock of the runtime host note. A lease or a timed override has a deadline on it, and within a run only that deadline ends it.

- **The claim record** holds, for the clock, the boot deadline, the boot id, whether the clock was trusted when the claim was made, and, only if it was, the wall-clock end. The wall-clock end is used for one thing: step 2 above.
- **A confirmed loss of time,** as after a pause of the virtual machine that no clock inside it counted, takes its length off what every lease and timed override has left, down to zero. From then on none runs longer than it was granted. A possible loss shortens nothing, so the first time sync after a cold boot ends no claim. The runtime host note defines both.
- **An operator’s end date** (“until 17:00”) becomes a boot deadline when it is set. If the clock is not trusted then, it is stored as a duration and shown as one.

### Standing claims from sequences

A deployed sequence is a standing writer. The boundary with the control runtime, agreed with the sequence deployment note (AIO-31):

- The runtime never calls a driver. After each accepted engine frame it hands each output to command authority as a write request that carries the deployment, the program revision (keyed by the SHA-256 of its CXF source, AIO-17), the binding revision (a minted bn\_ id), the frame’s engine time, number and UTC reading.
- The claim belongs to the deployment, and the revision is an attribute of it. Activating or rolling back a revision changes that attribute in one transaction. Nothing is released and nothing is written unless the value changes, so there is no gap.
- The claim has a short lease that each accepted frame renews. Renewal is an update in memory, with no database write and no device traffic, so one frame per second across a few hundred deployments is acceptable. A device write happens only when the value changes past the point’s deadband and minimum interval.
- If the runtime holds a frame or stops, renewal stops. When the lease runs out, the point’s behaviour on loss applies (next section).
- A request can be a release. A sequence gives up a point by sending one, for example from a paired enable output.
- A request refused for bounds, or a device write that fails, is a recorded outcome reported to the runtime, not a change of deployment state. Repeated refusals park the instance (AIO-7). While command authority has not yet taken a revision that changed what the claim rests on, a frame with another value renews the claim with the old one, and that is not such a refusal ([configuration-identity.md](configuration-identity.md), “Acts that only take authority away”). Holding a deployment is a person’s or the host’s act, never the result of one write.
- Fault rule outputs never arrive here. They go to the fault and event services.

Because sequence leases are short, they have all expired after a restart. They get a start-up grace period, long enough for the runtime to produce its first accepted frame, before they are released. From v0.6 Demand and Schedule claims have it too, for a claim in doubt (“What a start does with each claim”). That avoids a release followed at once by the same write. The grace lasts until the instance leaves Warming, bounded by the warming limit (for a claim in doubt by 5 minutes at most), and from v0.6 it begins for the claims on a network when that network opens ([configuration-identity.md](configuration-identity.md), “A second node of the site”; AIO-1275); the settling time is one field on the deployment, default none (AIO-7).

## Fail-safe: what an output does when something is lost

The node’s fail-safe is to let go. Field controllers keep their own loops, so a released point returns to the controller’s own logic and its relinquish default. On a virtual array the relinquish default is the node’s: a fixed one is written by the node, a following one hands the point back to the other writer, and with none the point is left at its value (“One priority array for every point”).

### Behaviour on loss, set per point

Each point on the allow list has one of three settings. It applies to automation claims (Demand, Request, Sequence, Schedule) when their source stops renewing, and it is also what a stop switch does to the point: there is one behaviour-on-loss field, not a second hold flag. A schedule's claim that is let go after its limit ends like a lease that ran out, so this setting decides. A writable node-held point always falls to its next claim or its default.

The ledger keeps with each claim the setting of its point, with its safe value and hold limit, and for a virtual array the write model and the relinquish default, and brings them up to date when command authority takes a revision that changes them. They count when a start has no allow list or level table that it can use ([configuration-identity.md](configuration-identity.md), “When apply fails part way”): the site may have said Hold for good reason, and a missing list must not release it. Where they cannot be read either, the value is held and the claim is listed for a person (design lead, 2026-12-23, AIO-733).

| Setting | What happens | When to use it |
| --- | --- | --- |
| Release (default) | The claim is released and the controller’s own logic takes over; on a virtual array, the next claim or the relinquish default | Almost every supervisory point: setpoints, resets, modes, requests |
| Hold | The last value stays until a person acts or a hold limit is reached. An alarm is raised | Equipment where a sudden change is worse than a stale value |
| Safe value | A value set at commissioning is written at the same level, then treated as a held claim | Where the controller’s default is known to be wrong for the site |

Agent claims always release. An agent has no hold setting.

### By failure

| What is lost | What the node does |
| --- | --- |
| An input to a sequence goes stale | The runtime holds the frame (AIO-7). The sequence’s claims stop renewing. When their leases run out, each point follows its setting |
| An agent, its model or its network | The agent’s leases run out and its claims are released to the level beneath |
| The API, or a service that commands, has ended or is given up | Its handle is closed at once, so whatever it still sends, or has waiting, is refused, the reset of a stop switch included. Only a release, the trip of a stop switch and, from v0.4, an act that only takes authority away pass ([configuration-identity.md](configuration-identity.md)). The key of a refused order is free again. Its replacement goes on with the claims. While there is none, a schedule's claims are held for the schedule's limit and the others end at their leases ([supervision-recovery.md](supervision-recovery.md), “The supervisor”; AIO-1111, AIO-1114) |
| An operator signs out or loses the connection | Nothing. The override belongs to the person and runs to its expiry |
| A person, agent, application or service is disabled, or its grant ends ([settings-and-rights.md](settings-and-rights.md), “Ending access”) | Cutting access never changes equipment by itself. A person's overrides run to their end; one held until released stays, and its review date becomes now. The register lists all of them as “access ended” until somebody with Write on the point releases or takes over each one. Claims on a lease, an agent's included, are not renewed and lapse. The Request claim behind an app's occupant requests is held by the request service, not the app, so the requests keep their times, running and waiting; they are listed for staff, who may end any of them (owner, 2026-12-21, AIO-159; [after-hours-requests.md](after-hours-requests.md), “Cancelling and ending”) |
| A device cannot be reached | The claim stays in the ledger marked unconfirmed. When the device answers, the node checks the slot and then applies or releases what is due |
| Storage fails | New and stronger claims are refused. Releases and expiries go ahead from memory and are recorded when storage returns. One call to the disk is waited for one second at most, also when the disk is busy, slow or never answers, and after a second together the store rests for a second. So a slow disk delays an end that is alone by just under two seconds at most. Of many ends that are due together the last one waits longer, and so does one that comes while a write is under way. From v0.6 the ends that are due together wait one second in all, whatever the disk does, and just under two with the call that is out (AIO-1280; [`supervision-recovery.md`](supervision-recovery.md), “A core write that has to wait”) |
| One claim in the ledger cannot be read | The node starts, and every other claim ends in time. The row is listed for a person with what can still be read of it. It is never changed, and its slot is never released by the node. New writes to its point are refused, and to every point when the row does not name one that can be read. An error of the store itself still refuses the start |
| Time was lost, as after a pause of the virtual machine | Once the loss is confirmed, each lease and timed override loses its length from the time it has left. Every value read before the loss is unusable until it is read again (AIO-405) |
| A virtual machine has no clock profile | Claims at every level except a person’s are refused, renewals included. Releases and expiries go ahead (AIO-405) |
| The clock cannot be trusted | Writes still work and leases run on the monotonic clock. After a reboot leased claims are released, except Schedule claims, which hold 60 minutes first, and claims in doubt, which wait for their source or the end of the grace; a restart of the node alone releases none for this (see “Leases across a restart”) |
| A planned restart (`node.restart`, its own exit code) or an update (the updater's console stop), or a restart the node makes itself, after a fault of its core or for frozen services (both with the exit code of a core fault) | Claims are kept and checked on start-up (the self-restart: owner, 2026-12-20, AIO-537, and 2026-12-22, AIO-756). An update waits at most one agent lease (60 minutes), then ends what is left of the agents' claims the way Stop agents does, and says so. It does not trip the switch: that stop is the update's own and ends with its health window, or when the update is abandoned ([node-lifecycle-security.md](node-lifecycle-security.md), “The update path”; AIO-272) |
| A planned shutdown: any stop signal, from `systemctl stop`, a host shutdown or a package upgrade; the node never reads intent from a signal ([`supervision-recovery.md`](supervision-recovery.md)) | Automation claims are released, paced, before exit. Operator overrides are listed and released unless a person chooses to leave them |
| A return to the previous build after a failed health window (the updater's console stop for a return) | Claims whose value was sent since the switch are released, paced, also one from before with a new value; the others are kept, and in the window of a restore or a rollback none is ([`node-updater.md`](node-updater.md)), except Request claims, which the returned node releases with their requests at its first start. What a crash or a device that did not answer has left is released by the build that comes back |
| A restore or a rollback (the updater's console stop for either) | Every claim is released, paced, as at a planned shutdown, because the restored or rolled-back ledger replaces the running one; while the updater holds `/var/lib/kelva/updater-out/hold`, neither the node nor its console socket starts ([`node-updater.md`](node-updater.md)) |
| The store starts in another box, or a node of the same site answers while this one starts | The node reads and commands nothing. Its claims are kept as they are, those that run out too, and nothing releases them, a stop signal included, until an administrator confirms that no other node runs the site. When the node commands on another network already, only the network where the other node answers is held (AIO-1275) |
| The node loses power or crashes | Nothing can be released until it is back. See below |

### The hard stop

This is the one case the node cannot handle alone. BACnet priority slots do not expire by themselves, so a node that dies leaves its values in place: a sequence’s last setpoint, or an agent’s valve command, with nobody enforcing the lease.

Three measures, in order of strength:

1. **Fast restart and a start-up sweep.** A supervisor restarts the node, and the start-up checks above release everything that expired. This bounds the exposure to the outage. It is always on.
2. **Write intent, not actuators.** Supervisory writes are setpoints, modes and requests wherever the controller offers them. A stale setpoint is far less harmful than a stale valve position.
3. **A fallback on the device.** Where the controller supports it, the controller itself lets go: either its own logic watches a heartbeat point the node writes, or a BACnet Timer object releases the slot on expiry. An earlier private research note cites the Timer object for this (BACnet 135-2016 clause 12.57); the clause was not checked here.

Decided by the owner on 2026-12-19: measures 1 and 2 always. For a direct output command by automation or an agent, such as a valve or a damper, require measure 3 or a point flagged at commissioning as safe to hold. People may command any allowed point, as they can in every building system today. The rule limits where level 3 agents and sequences may drive outputs directly on controllers that cannot be changed. The exposure grows as node schedules and demand strategies write more points, so for occupancy and demand targets the node offers a device-side fallback wherever one exists (a heartbeat point or the controller’s own timer), and the site’s risk page lists every written point that has none.

## The audit record

The audit record is an entry in the node’s one append-only journal, a table in the node store with the AIO-17 envelope, owned by a small crate at the bottom of the dependency order (decided by the owner on 2026-12-19, AIO-79). Command authority writes its entries in the same SQLite transaction as the change it describes; they are the journal’s command entries. An authority change and its record cannot come apart.

### What one record holds

| Field | Content |
| --- | --- |
| Who or what | The writer: a person, an agent, a deployment with its program and binding revisions, a schedule, or a service |
| Under whose authority | The grant used and its role. For an agent, the sponsor who issued the grant |
| What | Point, level, value and unit, lease and expiry, or a release |
| Why | The reason given. For a sequence, the frame time and sequence number. For an agent, its stated reason and a digest of the inputs it saw |
| Decision | Applied, shadowed, refused or failed, with the rule code and the limits that applied |
| Device evidence | What was sent, what the device reported after, and the slot in control |
| Links | The plan token of a dry run, and the record this one replaces or ends |

### What is recorded, and what is not

Every decision about a person’s or an agent’s claim is recorded: placed, renewed with a new value, refused, shadowed, released, expired, lost. Every change to grants, limits, the level table and the stop switches is recorded.

A sequence changes its outputs all day. Recording each value would bury the record. The audit record keeps the life of a sequence claim (acquired, revision changed, contested, released) and the history service (AIO-55) keeps the values.

### Why does this output have its present value

One query answers it from the ledger and the last array read:

- the claim in control, the node’s own, a field schedule’s or another writer’s, with its level and slot;
- every weaker claim it is shadowing, in order;
- for each, the audit record that placed it.

Command authority says which claim is in control. For a sequence claim, the control runtime says why the sequence asked for that value, through its output trace.

### Tamper evidence

The journal is one hash chain with one sequence space for every service: each entry carries a hash of the entry before it, so a removed or altered row is detectable, and the chain can be exported and checked off the node. Signing of records is left room for and not built. That is the level the regulated-site decision asks for: designed for, certified later.

### When disk runs short

History stops recording and marks the gap, and nothing is deleted (decided in AIO-55). The journal, the ledger and fault findings go last. A node that cannot write an audit record refuses new claims and still releases.

## AI off and AI on

The write path is the same in both. An agent is one more kind of writer, with the tightest grants.

|  | AI off | AI on |
| --- | --- | --- |
| Writers | People, schedules, sequences, demand response, services | The same, plus agent identities |
| Levels | The Agent level exists and is empty | Agents hold claims at the Agent level only |
| Grants | None for agents. No agent identity can be created | Per equipment class and action type, none by default, each with a sponsor and an expiry |
| Bounds | Applied to sequence writes | The same checks, with tighter limits and a required lease |
| Dry run | Used by people before a bulk change and by shadow mode | Also the agent’s way to test before it commits |
| Stop switches | Stop automation | Stop agents, and stop automation |
| Audit | Every decision | The same record, with the sponsor and an input digest |

Turning AI off on a running site is the Stop agents switch plus removing the agent identities. Every Agent claim is released and nothing else changes. Agents’ open proposals are the one difference: Stop agents withdraws them, and AI off leaves them to a person or their expiry ([agent-tools.md](agent-tools.md)).

An agent at autonomy level 2 never reaches this path as a writer. It drafts a proposal, a person approves it, and the write is made under the person’s own grant and recorded as theirs with the proposal linked. Approval performs the act the person chose, as that person: a node-held setting change, a schedule edit, or an override with an end date.

## Options rejected

| Option | Why not |
| --- | --- |
| Writes open to any authenticated caller, with protection as a setting | VOLTTRON’s model. Its locking was a separate service that callers could skip, and enforcement is still a flag per node |
| Priority numbers in code or in grants | The owner decided numbers are per site and editable live. Named levels make an edit a move of claims, not a change of rights |
| One fixed priority for everything the node writes | An operator at the node and a sequence at the node would be indistinguishable to the device and to any other front end |
| Claims kept in memory with timers | A restart loses every lease, and a Modbus register keeps its override for ever |
| Record the write after the device accepts it | A crash in between leaves a device value that no record explains |
| Release by writing NULL without reading first | It erases another operator’s override that sits at the same priority |
| Write into a slot whatever it holds | An agent could silently replace a person’s override |
| Write a lost slot again without limit | The node would fight another writer, flooding the trunk and hiding the conflict |
| Clamp an out-of-range value | The writer and the audit record would not show that a limit was hit |
| A separate, simpler path for sequences | Two paths drift apart. A faulty sequence must meet the same gate as a faulty agent |
| Leases timed by the wall clock alone | A clock step silently extends or cuts them |
| Honour every lease after a restart whatever the clock says | A node with no trusted clock could overstay by the whole outage |
| A retry after a timed-out write | The first write may have landed. On Modbus a repeat can be harmful |
| A dry run with its own logic | The plan and the commit would disagree. One decision function serves both |
| Policy inside each driver | BACnet, Modbus and Haystack would each enforce a slightly different rule |
| A build with no write code for watch-only sites | The product controls from the first release. A site that only watches leaves the allow list empty |
| A second approver for every change to write policy | Useful on regulated sites, heavy for a single integrator. Left as a later site option, with a fresh sign-in required now |

## What this asks of the engine, library and drivers

Very little is new. The drivers already expose the calls this design composes, and the engine is asked for nothing.

| Repository | What exists today (read in the code on 2026-12-19) | What this note asks |
| --- | --- | --- |
| rusty-bacnet | `bacnet-ops` has `write`, `relinquish`, `priority_array` and `preview_write` on a device, and a `WritePolicy` that by default refuses priorities 1, 2, 5 and 6. A timed-out write is never sent again. Value source encoding and the served side exist | Confirm that a client can read `Value_Source_Array` and `Current_Command_Priority` from a remote device through `bacnet-ops`. If not, one issue in RB. The node sets its own policy to allow priority 5 only on a device where the site mapped Emergency to it |
| rusty-bacnet | `relinquish` writes NULL and then reads the array | Nothing. The node composes read, compare, release and read back from the calls above |
| rusty-modbus | The client does not replay a timed-out write; with retries on it repeats one refused with exception 6, unless the host forbids it. Single and multiple register and coil writes, mask write and read-write multiple are present | Nothing. The checked write of a virtual array is a read followed by a write in the node |
| open-control-engine | A completed frame gives the outputs as name and value pairs. The engine states it has no fail-safe policy and that actuation and delivery are the host’s job | Nothing. Bounds and behaviour on loss are node configuration per point, not engine features |
| open-control-library | Point dictionaries name point roles | Later, optional: default command limits per point role, so a new site starts with sensible bounds. Not needed for the first release |
| rusty-haystack | Read on 2026-12-23 (0.10.1): `point_write` sets one level, and a null value releases it. It sends no `who` and no `duration`. Reading the write array has no call of its own and takes the raw `call` | Before Haystack writes are built: a `pointWrite` that takes `who` and `duration`, so that another writer can see who holds the level, and a typed read of the write array ([driver-binding.md](driver-binding.md)). How a remote server behaves is for the bench (AIO-422) |
| open-control-ontology | `oco:Claim_Level` carried an optional BACnet-only priority | Asked 2026-12-20 (AIO-780) and accepted as open-control-ontology issue 60 for its 0.2.0: `oco:levelPriority`, the slot from 1 to 16 of a level’s claims on any priority array, device or virtual. Who keeps a point’s array and its relinquish default is open-control-ontology issue 61, after 0.2.0 |

What this note asks of other platform notes:

- **AIO-7, the runtime host:** the hold decision for a stale frame, and the supervisor that restarts the node.
- **AIO-8, driver binding:** the allow list fields per point (limits, deadband, minimum interval, behaviour on loss; for a virtual array its write model as read, the relinquish default, whether it is shared and follows another writer, its power-up value if declared, and later the minimum on and off time), the device lanes, and the slow read of priority arrays.
- **AIO-9, the site model:** equipment classes and point roles as grant scopes.
- **AIO-10, alarms and events:** the events this note raises: contested point, abandoned release, outside override seen, stop switch tripped, override about to expire, and from v0.6 the overrides that a start found lost or not confirmed, sent, or brought into control (AIO-1284).
- **AIO-17, configuration and identity:** identities for people, agents and services, and the fresh sign-in step.
- **AIO-18, the API and agent interface:** the write, release, dry run and “what may I do” calls, and structured refusals.
- **AIO-37, the operator workspace (now designed in AIO-175):** the override register and the “who is in control” marker on every point.
- **AIO-19, running beside a BMS:** when the allow list proposes marking a virtual-array point shared, and on what evidence; and a field schedule’s slot refused per point, not as a table conflict, in the slot survey. Made in bms-coexistence.md, “Rule 2” (AIO-818, AIO-822).

## Cases for the permission check

The Cedar trial (AIO-59) ran these cases in Cedar and in role tables written in Rust, and both gave every stated answer. They stay part of the acceptance set of the permission check (AIO-113), each with its reason code.

| # | Writer | Request | Context | Expected |
| --- | --- | --- | --- | --- |
| 1 | Operator | Write a zone setpoint at Operator for 2 hours | Point on the allow list, operator role on the site | Allow |
| 2 | Operator | The same with no expiry | No “until released” right | Refuse: expiry required |
| 3 | Operator | Write at Emergency | Local session, no Emergency right | Refuse: level ceiling |
| 4 | Engineer | Write at Emergency | Has the right, session arrives through the site link | Refuse: local only |
| 5 | Engineer | Write at Emergency | Has the right, local session | Allow |
| 6 | Agent | Write a supply air setpoint at Agent, 30 minute lease | Grant for that point role on air handlers, value in limits | Allow |
| 7 | Agent | The same on a chiller | Grant covers air handlers only | Refuse: scope |
| 8 | Agent | The same, 3 °F from the sequence value | Limit is 2 °F | Refuse: bound, with the allowed range |
| 9 | Agent | The same with no lease | Lease required | Refuse: lease required |
| 10 | Agent | Write at Operator | Agents are capped at Agent | Refuse: level ceiling |
| 11 | Agent | Change its own grant | Any | Refuse: no self-grant |
| 12 | Agent | Any write | Stop agents is tripped | Refuse: writes stopped |
| 13 | Occupant action | Invoke “one degree warmer for 2 hours” on their zone | Invoke on the action, no Write on the point | Allow, within the action’s bounds |
| 14 | Occupant action | The same on another tenant’s zone | Scope is their own zone | Refuse: scope |
| 15 | Sequence | Write its bound output at Sequence | Deployment active, point qualified | Allow |
| 16 | Sequence | Write a point outside its binding | Not in the deployment’s scope | Refuse: scope |
| 17 | Operator | Trip Stop automation | Operator role | Allow |
| 18 | Operator | Reset Stop automation | Operator role | Refuse: administrator only |
| 19 | Administrator | Edit the level table so Agent is stronger than Operator | Fresh sign-in | Refuse: order rule |
| 20 | Data specialist | Read a point’s claims and audit trail | Read on the site | Allow, and any write is refused |

The trial drew the line. The engine answers who, where, at which level and whether a stop switch is tripped, so case 12 is a shipped rule. A bound that depends on a live value, as in case 8, is checked by the write path after the engine allows, and the refusal states the allowed range.

## Owner decisions needed

Eight questions, all answered by the owner on 2026-12-19. Each answer is recorded on AIO-15, and this note is then updated.

| # | Question | Recommendation | Status |
| --- | --- | --- | --- |
| 1 | On a BACnet device, is each active level written to its own slot, or does the node resolve and write only the winner? | Mirror each level to its own slot | Decided 2026-12-19: mirror |
| 2 | Does a new site start from a shipped default level table, or must the integrator set every number? | Ship the candidate default (5, 8, 10, 12, 14, 15; superseded: the shipped table is 7, 8, 10, 12, 13, 14, 15, see “The levels”). Writes stay off until a person confirms the table for the site | Decided 2026-12-19: shipped default, confirmed on site |
| 3 | When a sequence’s slot is found empty or holding another value, what does the node do? | Write again after a device restart, with a limit. Never fight another writer: mark the point contested and alarm | Decided 2026-12-19: rewrite if empty, never fight |
| 4 | Must every operator override have an end date? | Yes. Default 4 hours, ceiling 7 days for an operator, a separate right for “until released” with a review date | Decided 2026-12-19: required, with a separate right for until released |
| 5 | One stop switch or two? | Two: stop agents, and stop all automation. Low bar to trip, administrator to reset | Decided 2026-12-19: two switches |
| 6 | May automation or an agent hold a direct output command on a controller with no fallback of its own? | Only where the device has a heartbeat or timer fallback, or the point is flagged safe to hold. People are not limited | Decided 2026-12-19: only with a fallback or a flag |
| 7 | Must a point pass an on-site test write before automation or an agent may command it? | Yes. People with Write may command an untested point | Decided 2026-12-19: yes, for automation and agents |
| 8 | What counts as local for the Emergency level? | A signed-in person on the site network or at the console. Not the site link, not a relay, never an agent | Decided 2026-12-19: on site only |

## Follow-up issues this note creates

The decisions are answered, so these can now be cut from a settled note.

- AIO-59, the Cedar trial, ran the cases above; Cedar was chosen on 2026-12-20.
- AIO-58, demand response, and AIO-31, sequence deployment, can rely on the level table and the standing claim contract.
- One check in rusty-bacnet: reading `Value_Source_Array` and `Current_Command_Priority` from a remote device through `bacnet-ops`. An RB issue only if the check finds a gap.
- A model check of the lease and release rules under crash, restart and clock faults. An earlier private research proposal describes this in TLA+ and is the natural start. It is a test of this design, not part of the first release scope unless the owner wants it.
- Implementation issues for the ledger, the device lanes, the level table editor, the override register and the stop switches are cut in AIO-20.

## Amendments after the cross-feature reviews

Made on 2026-12-19, in place in the text above, by owner decision (fold the review corrections into the accepted notes). Sources: the command and safety review (C, G), the data flow review (DF), the gaps review and the loose ends doc. No owner decision of this note was changed.

1. Seventh level, Request, at default priority 13, for occupant request actions (owner decision 2026-12-19, G1; AIO-159). The level table, its order rule and the summary now list seven levels.
2. Device actions (time sync, reinitialise, communication control, acknowledge on controller, field schedule writes, BBMD and foreign-device table edits, device backup and restore, routing-table edits on site routers, the node's alarm recipient entry; the rights register's list, [settings-and-rights.md](settings-and-rights.md)) are one ledger entry kind beside property writes, off by default per network or device, held only by command authority (C3; AIO-85, AIO-192).
3. Physical effect before automation or an agent drives a direct output with a feedback point; commissioning evidence where none exists (owner decision 2026-12-19, G7; AIO-185).
4. One rights register owned by the permission issue (G4; AIO-113).
5. Stop agents also removes agent-made schedule one-offs at once and lists them (owner decision 2026-12-19, G6; AIO-183). Resetting Stop automation shows a dry-run plan and paces the re-assertion (G5).
6. One behaviour-on-loss field replaces the separate hold-on-stop flag; a schedule's claim that is let go after its limit ends like a lease that ran out (G12; AIO-104, AIO-180).
7. Untrusted clock at restart: one clock trust gate; Schedule claims are exempt from the boot release and follow the decided 60 minute hold (C2; AIO-83, AIO-184).
8. A refused or failed sequence write is a recorded outcome, not a state change; repeated refusals park (C1). The start-up grace lasts until Warming ends (C8). Both follow the runtime host note.
9. Sequence write requests cite the program key (SHA-256 of the CXF source) and a minted bn\_ binding revision, with the frame’s engine time, number and UTC reading (DF1, DF2, DF10; amended 2026-12-19).
10. Points with no device: published points (AIO-194) and writable node-held points (AIO-165), and the value beneath a level (AIO-166) (G2, G3, G9; boundary section of the data flow review). Permanent setpoint changes go through node-held defaults or overrides; Relinquish\_Default is not written in the first release.
11. The audit record is the command part of the one node journal in a bottom crate, written in the same transaction (owner decision 2026-12-19, DF17; AIO-79). The ledger, configuration and journal share one node store SQLite file (loose ends; AIO-79, AIO-180).
12. Disk full: history stops recording with gap marks and deletes nothing, as decided in AIO-55 (DF16).
13. An update waits at most one agent lease, 60 minutes, then ends what is left of the agents' claims the way Stop agents does, without tripping the switch (G10; AIO-64, AIO-272).
14. The hard-stop risk is managed with device-side fallbacks for occupancy and demand targets and a site risk page (G13).
15. An approved agent proposal performs the act the person chose, as that person (G8; AIO-158). Limits are stored in the point’s unit (DF11).

Stop automation also releases Request claims already in place and refuses new ones, like the other node automation; a point whose behaviour on loss is Hold keeps its value (owner decision 2026-12-19, AIO-159). Two requests on one point: the latest wins and restarts its duration, the bound is measured from the value beneath so requests never stack, and an opposite request cancels (owner decision 2026-12-19, AIO-159). The last three hold for adjustments; after-hours requests are all kept and the air runs until the latest end (owner decision 2026-12-21, AIO-159).

### Amendment for one priority array (AIO-780)

Made on 2026-12-20 in the text above, by owner decision: one sixteen-slot priority array with a relinquish default for every commandable point, mirrored from the device where it has one and kept by the node as a virtual array where it does not. Plain points no longer restore a value stored from before the claim: their virtual array falls to the next slot or to its relinquish default, which the configured value act sets. Node-held points are virtual arrays with no driver. The level table speaks of slots used on every point. Agreed with the scheduling pass the same day: the Schedule level is unchanged, and the slot a field Schedule object writes is shown as that schedule, observed or managed (the holder column of the array table). Revised the same day after the build lead’s review: the node’s values are a set kept with the intent; outside values have outcomes, a way out and a place in the register; a relinquish default follows another writer on a shared point (owner, question 4) and is written as its own ledger entry; a point with no relinquish default takes no agent claims, and automation only with Hold or Safe value; start-up, a change of array kind and short cycling of binary points have rules.

### Amendment after the priority array cross-note pass

Made on 2026-12-21 by the design lead in the text above, from the build lead’s cross-note pass over the notes merged on 2026-12-20 (AIO-816 to AIO-823). No owner decision changed.

- A followed relinquish default passes the same checks as a seeded one (quality, date, plausibility, the point’s limits and unit); a value that fails is an outside value and is not followed (AIO-816; threat-model.md, B21).
- A slot a field schedule holds is not an orphan at start-up, is listed as that schedule in the register and offers no takeover (AIO-818). The slot survey refuses it per point (bms-coexistence.md, Rule 2, step 5).
- Slots 5 and 16 are not assignable in the site table; Emergency alone may map to 5, on each device whose survey shows it unused. The old candidate table of question 2 is marked superseded (AIO-819).
- The Schedule row of “Two writers at one level” is one schedule per point, checked at save or publish; Demand and Sequence keep the deployment check (AIO-821).
- An ask of the BMS note: when the allow list proposes a shared point (AIO-822).
- Words: another writer, outside value and outside override, kept apart from a field schedule holder; a live table edit moves virtual-array claims in the ledger only; the checked write replaces “restore-if-still-ours” (AIO-823).

### Amendment on the clock of a lease

Made on 2026-12-19 in the text above, from the design lead’s note on engine time and outages: leases run on the boot clock alone. This replaces the rule that a lease ends at the earlier of two ends. For a confirmed loss the result is the same. A claim made while the clock was untrusted has no wall-clock end and does not outlive its boot.

### Amendments on start-up

Made on 2026-12-19 in the text above. The wait for the first trusted clock is the owner’s decision; it does not apply to v0.1, which takes every clock as untrusted after a boot. A claim whose write was not confirmed is ended and not deleted (design lead; AIO-71). Every write to a replaced device is refused, a person’s included; the driver binding note has the rule.

### Amendment after the Open Control status of 19 December

Decided by the owner on 2026-12-19 (card): the shipped default for Emergency is BACnet priority 7, not 5. Priority 5 is critical equipment control: an Emergency write or release there can replace or clear an interlock’s value, and it outranks 6, minimum on and off. rusty-bacnet’s default write policy refuses 1, 2, 5 and 6, so 5 would also be refused on every device as built. At 7 Emergency still outranks every other level the node writes. A site may map Emergency to 5 on each device whose slot survey (AIO-144, AIO-253) shows slot 5 unused there; the policy is widened for those devices only. The table stays a site setting, edited live, with the order rule enforced. Source: the engine and library status of 17:45 UTC, which asked for the check.

## Sources, and what was not checked

Read for this note on 2026-12-19:

- [AI-optional control](ai-optional-control.md), in full.
- Ideas worth carrying over from an earlier private prototype: writes and safety.
- The command arbiter design of an earlier private prototype, in part. It is the main source for claims, release without stomping, budgets, the stop switch and the restart rules. Its other sections were not reread.
- VOLTTRON design lessons for the site node, Demand response and optimization deep dive and Kelva platform outline and technology survey, the passages on writes, priorities and command authority only.
- An earlier private research proposal on lease-verified write admission, the passages on lease mechanisms only.
- rusty-bacnet at commit `f7b6df9`: the `bacnet-ops` device write, relinquish, priority array and preview functions and the write policy. rusty-modbus at `70c8e50`, and at `28d8ce3` on 2026-12-23: the client write methods and retry rules. open-control-engine at `a6f44d6f`: the host responsibilities document, the fail-safe and lifecycle sections.

Not checked:

- The BACnet standard itself. Statements about priority levels, the Timer object and the value source properties come from the driver’s documentation and the archived notes.
- Whether `bacnet-ops` can read the value source properties from a remote device.
- How a real Haystack server handles writes. The client’s calls were read on 2026-12-23.
- How existing BMS products handle override expiry today. The required end date in question 4 is proposed without that comparison.
- How many existing field controllers offer a Timer object or can be given a heartbeat. This decides how much question 6 costs in practice.
- Any numbers. The default lease, budget and override durations are proposals with no measurement behind them.
- Nothing was prototyped.

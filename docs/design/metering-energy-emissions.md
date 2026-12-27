# Kelva design note: metering, energy and emissions (FS-21)

Exported on 2026-12-19 from the accepted note. This file is now the source: amend it by pull request. Diagrams were not exported; a line in italics marks where each one stands in the original.

## Summary

Kelva should treat energy as a ledger: trusted meter intervals first, then energy by meter, building and use, then Scope 1 and location-based Scope 2 emissions from published factor sets, each result stamped with the factor edition it used. Nothing here needs the engine; it is host work on top of the accepted history, site model and demand notes.

- **Status.** Accepted by the owner on 2026-12-19; design only, nothing built or measured. Feature set FS-21 (tracking issue AIO-43, Split, horizon Next) has had no design note until now.
- **What it proposes.** A new service crate, `kelva-energy`, that turns meter readings into quality-marked 15-minute energy intervals, rolls them up in site local time, sums virtual meters, normalizes for weather, and converts energy to emissions with versioned factor sets.
- **What it leaves out.** Tariffs and invoices (commercial, by owner decision), market-based Scope 2 on the node, Scope 3, and any number that is not traceable to a meter, a factor edition and a method.
- **What the review found.** The library’s 137 fault cards carry an `emissions` block, but its `scope` field is written six ways and its `method` field has values outside the schema; Brick has meters but no emissions terms; the two common marginal-emissions services cannot be redistributed under their free terms.
- **What waits on the owner.** All six owner questions were answered on 2026-12-19, each as recommended; the note was accepted the same day.

**Amended on 2026-12-21 (owner; AIO-317, AIO-930, AIO-934, AIO-342).** Modbus meters over TCP are read in the first release. A check for unusually high use and the month’s peak demand join it (“High-use check”, “Rollups and periods”). The energy pages are drawn and split into sized issues (“The energy pages”), and energy work lands on them. A new meter fact, the highest plausible rate, and the sensor check catch a counter that is decoded wrongly. Baselines and savings for one site have their own design note ([energy-baselines.md](energy-baselines.md)) and are built at v0.14 Savings, after v0.13 Link.

*Diagram: Every figure traces to a meter reading, a fact and a factor edition (energy and emissions data path · 3 inputs, 3 steps, 3 outputs)*

Readings, accepted facts and factor sets go in; intervals, the ledger and emissions are computed in order; every output names the inputs it came from.

## What exists today

The pieces Kelva needs are scattered: the library describes fault impact in words, Brick models meters, the BACnet stack reads accumulators, and three accepted Kelva notes already hold the hooks. Read on 2026-12-19 at engine `707105d9`, library `06e0bab`, ontology `41d5154`, rusty-bacnet `f7b6df9`, rusty-modbus `70c8e50`, kelva `d72aaa5`.

| Where | What it has for energy and emissions | Finding |
| --- | --- | --- |
| Engine | CDL blocks that can integrate and sum (`IntegratorWithReset`, `MovingAverage`, `MultiSum`); no energy, cost or emissions concept | Nothing to ask. Accounting is not control, so it stays in the host. Integrating power inside a program would also inherit the frame period’s Euler error. |
| Library: fault cards | All 137 cards carry `energy_impact {affected_subsystem, savings_range, climate_sensitivity, runtime_estimation}` and `emissions {scope, method}`, plus prose sections | `emissions.scope` is written six ways over all 137 cards: `"2"` 70, `"1+2"` 26, `"1\|2"` 20, `"1"` 13, `"1/2"` 7, `"N/A"` 1. SCHEMA.md gives no value list and no check covers it. The library proposes `"1\|2"` = one, the other or both depending on the plant (`"1/2"` folds into it) and `"1+2"` = both at once ([library #316](https://github.com/jscott3201/open-control-library/issues/316)). |
| Library: fault cards | `emissions.method`: `PROXY_EMISSIONS` 68, `QUALITATIVE_EMISSIONS` 50, `DIRECT_EMISSIONS` 17, plus `MEASURED_KWH_X_GRID_FACTOR` on `PMP-0006` and `QUALITATIVE_ONLY` (an `estimation_method` value) on `HX-0002` | Two cards are off any list. Prose names an avoided-emissions basis (“MOER” on several cards) that is not a field. Three cards call their method qualitative yet print a kg CO₂e range (`AHU-0004`, `FCU-0001`, `RTU-0006`); Kelva never shows those ranges as estimates. |
| Library: fault cards | `runtime_estimation` is prose. The library ships no executable estimates (library owner decision, 2026-12-19): under [library #292](https://github.com/jscott3201/open-control-library/issues/292) it publishes each formula’s terms, units and basis as data, with the carrier per term and the inputs a host must supply | Kelva does the calculation from those terms. Both facts Kelva asked for (carrier, and thermal versus input energy) are requested on #292. |
| Library: fault cards | Several cards cite “Energy Impact Reference §4.4”; one card prints “typical range 2,000–15,000 kg CO₂e/yr” | The reference is not in the repository. A population range must never show as a site figure (already decided on AIO-16). |
| Library: point dictionaries | Equipment-level power points exist (`Active_Power_Sensor` 5, `Thermal_Power_Sensor` 9, `Natural_Gas_Flow_Sensor`, `Fuel_Input_Power`) | No meter equipment family, which is right: meters are site facts, not rule inputs. |
| Ontology (Brick 1.5.0 pin) | `Meter` and its kinds (electrical, gas, water, chilled water, hot water, thermal power, building-level variants), `hasSubMeter` / `isSubMeterOf`, `meters` / `isMeteredBy`, `isVirtualMeter`, energy and demand sensors, PV and EV charging classes | No emissions, emission factor or GHG terms anywhere. Brick 1.5.0 also has `electricalFlow` (import, export, net, absolute; electricity only, no sign convention), `aggregate` on a point (interval and function), `Power_Sensor` and `Building_Meter`. The rest of the meter facts are asked for in [ontology #52](https://github.com/jscott3201/open-control-ontology/issues/52); their module is not settled. |
| rusty-bacnet | Accumulator and Pulse Converter objects, with Scale and Prescale codecs; inventory treats them as their own case | Meter registers over BACnet are covered. Not checked: reading Value\_Before\_Change or Logging\_Record to detect a register reset. |
| rusty-modbus | Raw register reads and writes | Most meters speak Modbus. Typed decoding (32-bit and 64-bit values, word order, scaling, a scale held in another register) belongs to the stack and is on its `dev` branch ([rusty-modbus #152](https://github.com/jscott3201/rusty-modbus/issues/152)); the driver passes the types and checks the result. Modbus TCP reads are in the first release (owner, 2026-12-21). |
| Haystack (rusty-haystack driver) | `meter` equip with `siteMeter` or `submeterOf`; `hisTotalized` for registers; `import` and `export` with `net = import − export` | A clean mapping source for meter role, hierarchy and register kind. |
| Kelva: accepted notes | Histories: 15-minute UTC rollups with coverage, no interpolation, mark-invalid only. Site model: `meters` link table with medium, derivations, proposed and accepted facts. Demand: billing meter and tariff facts, interval demand series (AIO-163). Faults: impact only from measurements, one blended rate per carrier, capacities on equipment (AIO-80). | The hooks exist. What is missing is the meter model as a whole, the energy ledger, factors and the views. |
| Kelva: feature map | FS-21 Metering and energy: open single-site records and views; reserved benchmarking and measurement and verification. FS-22: tenant usage records open, rates and invoices reserved. | The M&V line is tested in owner question 2. |

## Scope: what the node does and does not do

The node owns everything that needs the building’s own meters and time series; anything that needs contracts, prices or other buildings happens elsewhere, fed by the node’s exports.

**The boundary is one site.** A site holds buildings, and energy is attributed down the meter tree to buildings, systems, equipment groups and tenant spaces. A portfolio total is the job of a reserved portfolio service.

| Emissions category | What it covers in a building | On the node |
| --- | --- | --- |
| Scope 1, stationary combustion | Gas, oil or propane burned in boilers, furnaces, rooftop units, generators | Yes: fuel meters × fuel factor. |
| Scope 1, fugitive refrigerant | Refrigerant lost from chillers, heat pumps, split systems | Later: needs service records (kg added × global warming potential), not meters. |
| Scope 2, location-based | Purchased electricity, district steam, chilled or hot water, at the grid or network average | Yes: the default method. |
| Scope 2, market-based | The same energy at the rate of the supplier contract, certificates and residual mix | No: the node exports hourly consumption per grid region; the calculation happens in a reporting tool. |
| Regulatory coefficients | A jurisdiction’s fixed factors, such as NYC Local Law 97’s per-period coefficients | Yes, as a factor set like any other. |
| Avoided emissions | The emissions a fixed fault or a demand event did not cause | Yes, labelled with its basis (average or marginal). |
| Scope 3 | Supply chain, travel, waste, upstream fuel | No. |

**What the node computes.** Energy intervals with quality, rollups, virtual meters, load profiles, weather-normalized use, energy use intensity, emissions by scope and method, avoided energy and emissions for fault cases and demand events, and a cost estimate at one blended rate per carrier (already the fault note’s rule).

**What it does not compute.** Tariff bills, demand charges in currency, rate optimization, tenant invoices (commercial or out, by owner decision); certified M&V reports; carbon offsets or certificate retirement.

**Open core line.** Everything above is single-site and open (MIT or Apache-2.0), in line with “everything single-site open”. Single-site baselines and savings are open and portfolio benchmarking stays reserved (owner, 2026-12-19, owner question 2).

**Works with AI off.** Every number here is computed by the node from meters, facts and factor sets. Agents read results and may propose meter facts; they choose no factor set and change no result.

## Tracking: meters you can trust

A meter is equipment in the site model with a handful of accepted facts; its readings flow through the existing point and history path, and the energy service never reads a driver directly.

### Meter facts in the site model

Each fact is proposed or accepted, with a source, like every other site model fact. Only accepted facts feed the ledger.

| Fact | Values | Why it matters |
| --- | --- | --- |
| Class | A Brick meter kind (`Electrical_Meter`, `Gas_Meter`, `Thermal_Power_Meter`, `Building_Electrical_Meter` and so on) | Generated graph and binding stay Brick. |
| Carrier | Electricity, natural gas, fuel oil, propane, district steam, chilled water, hot water, water | Picks the factor and the unit family. |
| Role | Billing, main (site or building), sub, check | Billing feeds demand (AIO-163); main and sub build the tree. |
| Parent | Another meter (`isSubMeterOf`) | The tree, and the unmetered remainder. |
| Serves | Building, space, equipment or equipment group (`meters` / `isMeteredBy`) | Attribution: what a meter’s energy belongs to. |
| Direction | Import, export, or net with a sign convention (import positive) | Solar, storage and EV charging. |
| Multiplier | CT or PT ratio, pulse weight | A change starts a new series epoch. |
| Type approval, seal, last test date | What the site recorded about the meter being approved for sub-billing: approval reference and seal number (untrusted text, at most 64 bytes each), date | Optional (owner, 2026-12-21). Shown as “not known” when empty. Accepted under the Energy work right, like every meter fact ([settings-and-rights.md](settings-and-rights.md)). Nothing gates on them: the node never decides that a meter is legal for trade. |
| Register modulus | The value a register wraps at, if any | Tells a rollover from a reset. |
| Highest plausible rate | The most the meter could ever register, in its rate unit; the service size is a good source | A rise faster than this is a bad reading, not energy. Required for a register read over Modbus (“A register read over Modbus”), optional elsewhere. |
| Grid region | A factor set’s region code (an eGRID subregion, a country, a utility) | Location-based Scope 2. |
| Virtual | Yes, with a formula over other meters (`isVirtualMeter`) | Sums and differences without new hardware. |

Proposers, as in the site model note: device profiles, Haystack tags (`siteMeter`, `submeterOf`, `hisTotalized`, `import` and `export` map straight across), equipment templates, file import and agents. People accept.

**Vocabulary.** Where Brick 1.5.0 has a term, the generated graph uses it: `Building_Meter` and its subclasses for main meters, `electricalFlow` (import, export, net, absolute) for direction on electricity, `aggregate` (interval and function) on interval-value points, `Power_Sensor` for rates. Kelva reads import as positive. The utility’s meter, check meters, the running-register mark, register modulus, multiplier and grid region stay in Kelva’s own schema (for the billing meter the ontology will record only that it belongs to the utility, never its tariff: owner, 2026-12-19) until [ontology #52](https://github.com/jscott3201/open-control-ontology/issues/52) settles them.

**Multiplier, raw or applied.** Sources give both. A BACnet Accumulator reports a raw count, with Scale and Prescale beside it; Modbus meters vary by make (some publish engineering units, some a raw value with a CT or PT ratio in another register, which a register map entry can name so that the driver applies it); Haystack `hisTotalized` points normally arrive in engineering units. So each meter point’s binding records the multiplier and whether the source already applied it, Kelva applies it once at the binding like a unit conversion, and a change to either starts a new series epoch.

### What a meter reports

A meter’s points come in three kinds, and the service prefers them in this order:

1. **Register**: a running total of energy or volume (BACnet Accumulator or an analog value, a Modbus counter, a Haystack `hisTotalized` point). Exact across gaps, because the difference of two readings is the energy between them.
2. **Interval value**: energy per interval as the utility or meter publishes it (Green Button, utility CSV, a meter’s own interval log). Exact for each interval it covers.
3. **Rate**: power or flow. Integrated over time only when samples are no further apart than a bound (default 60 s), and every interval made this way is marked *integrated*.

### Where readings come from

Live drivers (BACnet first; Haystack and Modbus TCP in the first release); device log backfill (BACnet Trend Log, v0.12 by the histories decision); file import of utility interval CSV and Green Button files; utility bills as manual entries on manual points (AIO-326), and after v0.12 as bills with a start and an end ([energy-baselines.md](energy-baselines.md)); Haystack pull from an existing building management system. History already records each sample’s origin.

### Meter events

- **Rollover**: a drop that fits the register modulus is a wrap, counted forward.
- **Reset or unexplained drop**: the interval is marked *broken*, a check alarm is raised, and a person says what happened. The service never guesses.
- **Rise too fast**: a rise larger than the highest plausible rate times the time between the two readings is no energy. The interval is marked *broken*, the check alarm is raised, and the total does not move. This is what catches a counter decoded with its words in the wrong order, where every single value looks possible. It applies to a wrap too: a drop counts as a rollover only if the rise it implies is plausible.
- **Replacement**: a person records the old meter’s final reading and the new one’s first; a new register epoch starts. Energy across the swap is the two partial differences.
- **Multiplier or unit change**: a new series epoch, as in the histories note.

### A register read over Modbus

A counter decoded with its words in the wrong order still looks like a counter, and every total built on it would be wrong. So the ledger takes a register read over Modbus only when two things are in place:

- **The highest plausible rate** is an accepted fact. Without it the point is still collected and trended, and the meter’s facts cannot be accepted: the refusal is a typed error that names the missing fact.
- **A sensor check that passed and still stands**, with the meter’s display as the instrument ([engineering-commissioning.md](engineering-commissioning.md), “Sensor checks”), or, where the meter has no display, a waiver of it. A changed data type, order or scale in the entry ends either one, and so does a publish that changes the accepted multiplier of a scale register, as a changed scaling ends any sensor’s check. A power of ten that moves in its register does not ([driver-binding.md](driver-binding.md), “Modbus”).

**The waiver** is the one that note already has: a waiver of the Check out stage that names this one point, kept in a commissioning job, which may be the one meter. It takes the Commissioning records right, so an Engineer records it and an Analyst cannot; no agent may. It carries a reason that says how the reading was judged instead, such as against a clamp meter or a bill, and a review date at most a year away (a guess). From 30 days before that date it stands on the Overview’s list of decisions. Once the date has passed, new intervals are “reading not checked” until a person renews the waiver or checks the reading. A sealed month does not change.

Until a check or a waiver stands, the meter says “reading not checked” and its intervals are missing, never zero. History keeps the readings meanwhile, so once one stands the intervals are computed from them, back to the point’s last change of decoding. Accepting another multiplier counts as one.

Tests: a register with neither; a waiver recorded by a person without the right; a waiver whose date passes in the middle of a day, then its renewal, with no energy lost or counted twice; a changed word order under a waiver, which ends it like a check; and a multiplier that changes in the middle of a day and is accepted the next, with no interval computed across the change.

### Quality of every interval

Nothing is filled in silently. Each 15-minute interval carries one state and a coverage share.

| State | Meaning |
| --- | --- |
| Complete | Bracketed by readings at or near both edges. |
| Integrated | Computed from a rate, within the sampling bound. |
| In span | A gap that two register readings bracket: the total over the span is exact, its split across intervals is unknown. A day or month that contains the whole span is complete. |
| Missing | No basis at all. A gap is never shown, summed or charted as zero. |
| Broken | A reset, an unexplained drop or a rise too fast to be real, waiting for a person. |
| Invalid | Marked invalid by a person, as histories allow. |

An estimate is never stored in place of a reading. A person may ask for a labelled estimate in a report (for example, a missing day filled from the weather baseline), and it stays a separate, labelled record.

### Reconciliation checks

- **Unmetered remainder**: parent minus the sum of its children, kept as its own virtual meter. Below zero beyond a tolerance (default 2% of the parent) raises a check alarm: a child meter reads high or a multiplier is wrong.
- **Bill check**: the billing meter’s month against the utility bill, where a bill is entered: from the bill import once it exists ([energy-baselines.md](energy-baselines.md)), else from the manual point. A difference beyond a tolerance (default 1%) raises a check alarm.

### High-use check

Decided (owner, 2026-12-21, AIO-934), for v0.11.1 Energy. The checks above find bad data; none finds a building that ran all weekend. This one compares a meter’s use with a limit a person set, and works with AI off. It raises an alarm and does nothing else: it writes to no equipment and starts no demand event.

- **Two limits per meter, both off until a person sets them.** One applies outside occupied hours; the other, optional, applies at any time. A share of occupied use was rejected: it moves with the season, and nobody can check it against the plant.
- **What a limit is.** An absolute rate that carries its value, its unit and the meter’s carrier: kW for electricity and thermal energy, the metered unit per hour for gas and liquid fuels, such as 55 kW or 12 m³/h. A value that is not finite and above zero, a unit of another family, and an any-time limit below the outside-hours one are refused with a typed error. If the meter’s unit or carrier changes later, the check says “not evaluated: limit needs review” until a person confirms or changes it.
- **A suggestion, never a default.** The page may show the 95th percentile of the meter’s complete intervals outside occupied hours over the last 28 days, once at least 95 % of them were measured. It is labelled a suggestion and is in force only if a person sets it.
- **What is compared.** The mean rate over each 15-minute interval, from the ledger. Only intervals that are *complete* or *integrated* are judged. An interval counts as outside occupied hours only when all of it is; one that straddles a change counts as occupied.
- **When it raises.** After the hold: judged intervals in a row over the limit that add up to 60 minutes, which is 4 of them. A site sets the hold from 15 minutes to 24 hours in steps of 15. An interval at or under the limit starts it again. An interval that cannot be judged neither adds to it nor resets it, so scattered gaps do not hide a long run; more than 4 of those in a row start it again and show “not evaluated”.
- **When it ends.** At the first judged interval at or under the limit, or, for the first limit, when occupied hours begin. The alarm keeps when it began, the highest interval and the energy used above the limit.
- **When the limit changes.** Clearing it ends an active alarm with that as the cause. A new value judges an active alarm again from the next interval, and a count in progress starts again there. Intervals already judged keep the limit they were judged by.
- **Occupied hours** come from the schedules that govern the spaces and equipment the meter serves, in site local time, with their calendars and one-off changes. The meter is outside occupied hours only while all of them are unoccupied; standby counts as occupied. An after-hours request ([after-hours-requests.md](after-hours-requests.md)) counts as occupied for its places from its actual start until it ends, at its booked end or earlier when it is cancelled, stopped or loses its claim; one that never started does not count; an operator’s override or a wall button does not, because equipment left on by hand is what the check is there to find. A meter whose areas keep different hours is therefore judged only when the last has closed, and a server room that never closes would switch the check off for the main meter. So a person may name the schedules the check follows instead, and the panel shows which ones it uses. After-hours requests arrive at v0.16 Tenants (AIO-159). Until then this input is always empty, and a meter follows its schedules, their calendars and one-off changes alone.
- **Warm-up.** Plant starts before people arrive. Intervals in the last 2 hours before occupied hours raise nothing against the first limit, and neither add to its count nor reset it; a site sets the length, from none to 6 hours in steps of 15 minutes. An alarm raised earlier in the night stays; an interval at or under the limit during the warm-up ends it, as at any other time, and otherwise it ends when occupied hours begin.
- **Clock changes and holidays.** Intervals are kept in UTC, and the hold and the warm-up are elapsed time, so a 23 or 25 hour day needs no rule. A holiday is whatever the calendar makes it.
- **A changed schedule** counts from when it was changed. Results already given stay as they were, with the schedule revision they used.
- **Late data.** The ledger keeps when each interval first became complete. One that arrived more than an hour after it ended is judged for the record, shown on the meter’s page as “judged late”, and raises nothing.
- **“Not evaluated”** is a result, with its reason: no schedule for what the meter serves, no fresh intervals, a broken register, facts only proposed, a limit that needs review, a clock the node does not trust. An alarm already raised stays, marked so. It never reads as “normal”.
- **The same answer after a restart.** The result is a pure function of four inputs: the ledger, the schedule revision, the after-hours requests with their actual start and end (none before v0.16 Tenants), and the limit revision. An interval is judged once it is over, when those times are known. An occurrence is named by its meter, its limit and its first interval, so a restart in the middle of a run loses no count, and judging the same intervals twice raises nothing twice.
- **The alarm.** One per meter and limit, class Energy, through the alarm service’s posted intake; it is not a fault rule and opens no case. Priority is Low by default, so it shows on Attention at once and, by the rule for Low alarms outside working hours, reaches people with the morning digest: a weekend run is told on Monday morning. A site that wants to be told at once raises the priority. The proposed default route of the Energy class tells the Analyst role, or the Engineer role where nobody holds Analyst, with no later step. The alarm carries the interval, the use, the limit and the hours it was judged by.
- **Who does what.** Setting, changing or clearing a limit, and naming the schedules it follows, is Energy work with a reason ([settings-and-rights.md](settings-and-rights.md)); an agent may only propose it. A person who may operate alarms acknowledges or shelves the alarm like any other. Its priority is changed with the right to engineer alarms, to Low, Medium or High and never Critical. The right to tune alarm limits does not reach it, because this limit is not an alarm rule.
- **Where it is kept.** The limit is an operated record of the energy service: journaled with who and why, with a history of its values, and it never moves a site revision. Like every operated record it is in the bundle and the configuration export ([data-and-service-patterns.md](data-and-service-patterns.md)). It is new at v0.11.1, before the first release, so it is part of the first frozen layout.

The 60 minutes, the 2 hours, the 1 hour and the figures of the suggestion are guesses for the bench and real sites to correct. The bench holds a known answer for a weekend run, a normal weekend, a holiday, a gap, a clock change, a changed schedule, a warm-up, a meter whose areas keep different hours, an interval that straddles closing, a limit changed in the middle of a run, a restart in the middle of a run, a burst of late data that raises nothing, and a lost meter and an untrusted clock that both read “not evaluated”. Two cases join them at v0.16 with the requests themselves (AIO-159): an after-hours request, and one that ended early with the equipment left running. Unit tests refuse each bad limit and judge the same intervals twice.

## Calculation

Every figure is built from 15-minute UTC energy intervals, the same grid as the history rollups, and every figure carries its coverage and the inputs it used.

### Energy per interval

For a register, the energy of interval *k* is the difference of the latest readings at or before its two edges (the same rule replay uses), times the multiplier, with rollovers counted forward:

```latex
E_k = m \cdot \big(R(t_{k+1}) - R(t_k) + n_k \cdot M\big)
```

where *m* is the multiplier (1 when the source already applied it), *R* the register reading, *M* the register modulus and *n\_k* the number of rollovers in the interval. A reading counts as “at the edge” when it is no older than a tolerance (default 2 minutes); otherwise the interval is *in span* or *missing*. Interval values are taken as published. Rates are integrated with the trapezoid rule and marked *integrated*.

### Units and fuel energy

Electricity and thermal energy are kept in kWh. Gas and liquid fuels are kept in their metered unit (m³, therm, litre) and converted to energy with a heating value that is an accepted site fact, with its basis (gross or net). A factor set states which basis it expects; a mismatch is refused, not converted quietly.

### Rollups and periods

Hour, day, month and year roll up in the site’s local time zone, so a daylight saving day has 23 or 25 hours. Fiscal year start and billing periods are site settings; billing periods come from the billing meter facts. A rollup is complete only when every interval in it is complete or inside a span that the rollup contains whole.

**Peak demand** (owner, 2026-12-21). Each calendar month also keeps its highest interval demand and when it happened, with the share of the month that was measured. It uses the billing meter’s own demand interval where its facts give one ([demand-response.md](demand-response.md)) and 15 minutes otherwise, and says which. A 30 or 60 minute peak is the mean of a fixed clock block of 15-minute intervals, and a block with a hole in it is no candidate. Fixed blocks are all this figure offers, and it says so: a rolling window, or blocks lined up with the utility’s, belong to demand response, so on such a tariff this figure can be lower than the bill’s. The bill’s own period may differ too, so each figure names its period. Two equal peaks show the first and the count. Only intervals that are complete or integrated can be a peak, so a peak in a month with gaps is “the highest measured”. The peak is stored with the sealed month; a revision computes it again and shows both. It is a figure to read: projection, targets and shedding stay with demand response.

### Virtual meters and attribution

A virtual meter is a signed sum of other meters, for example a building total or the unmetered remainder. Any member missing makes the interval missing, the same rule as the ontology’s derived-point eligibility ([ontology #35](https://github.com/jscott3201/open-control-ontology/issues/35)). Energy is attributed to buildings, spaces, systems and tenants only through `meters` links. Allocation by floor area or fixed shares is a later, labelled kind of virtual meter. A tenant’s share of a shared meter is a dated fact on the tenant record from v0.16 Tenants ([site-model.md](site-model.md), “Tenants”); splitting the units by it stays open and comes with the statement per tenant, after the first release (owner, 2026-12-21). Rates and charges are not in the node.

### Normalization

- **Degree days** from the site’s outdoor air temperature point, with heating and cooling base temperatures as site settings (defaults 18 °C and 18 °C). A weather service is a later source.
- **Energy use intensity**: annual site energy over gross floor area, an accepted building fact.
- Source energy and national medians belong to the benchmarking export, not the node.

### Baselines and savings

Settled in [energy-baselines.md](energy-baselines.md) (AIO-930; owner, 2026-12-21): a savings study compares a meter with a weather baseline, a regression of daily energy on outdoor temperature, and gives a saving with its range, “no clear change”, or no result with the reason. The baseline locks when the savings period begins, or the study says there is none. Import of utility interval files and bills is built with it. All of it is built at v0.14 Savings, after v0.13 Link (AIO-931). A study uses neither the degree-day trend above nor its 18 °C base. The demand response baseline (10 of 10) stays its own method for event days, and no screen says “baseline” alone.

### Emissions

```latex
G = \sum_k E_k \cdot f(\text{carrier},\, \text{region},\, t_k)
```

- An annual factor applies to every interval of its validity year; a monthly or hourly factor applies to its own period, and only when the set has one.
- Every result records its method (location-based, regulatory, marginal), the factor set, edition and digest, the global warming potential basis, and its coverage.
- Emissions are computed over measured energy only. Missing coverage is shown, never scaled up.
- Fault cases: avoided emissions = the case’s measured waste energy × factor, which Kelva computes from the terms, units and inputs the library publishes as data (#292); the library ships no executable estimates. Demand events: baseline minus metered × factor. Each is labelled with its basis (owner question 6).

### Cost

Energy × one blended rate per carrier, a site setting, labelled “estimate at a blended rate”. Never a bill, never a tariff.

### Sealed results

When a month closes (default: 7 days after its end, for late data), its ledger is sealed: totals per meter and carrier, emissions per method, the factor editions used, and a digest of the inputs. Late data, a corrected meter fact or a new factor edition makes a new revision with a reason; earlier revisions stay readable, so a report can always be reproduced (owner question 4).

## Emission factors

Factors are versioned data with a licence, never constants in code: Kelva ships the public sets it may redistribute, lets a site add its own, and reaches licensed services only with the site’s own key.

### A factor set

Each set is one manifest plus its rows: id, publisher, title, edition, release date, licence, source URL, digest; kind (location average, regulatory, marginal, residual mix); gas basis (CO₂ or CO₂e, and which IPCC report’s global warming potentials); unit; carriers; region codes; temporal resolution (annual, monthly, hourly); validity period; and, for fuels, the heating value basis it expects.

The site chooses, at runtime, which set applies per carrier, region and method, with a sensible default by country. A new edition never changes a sealed month; recalculating with it makes a new revision.

### Candidate sets

| Set | What it gives | Licence | Ship in Kelva? |
| --- | --- | --- | --- |
| [EPA eGRID2023](https://www.epa.gov/egrid/summary-data) (released 2025-01-15, revision 2 on 2025-06-12; no later edition announced) | Annual total output rates for CO₂, CH₄, N₂O and CO₂e for 27 US subregions; national CO₂e 770.884 lb/MWh | Not stated on the pages read; US federal works are usually public domain | Yes, once the licence is confirmed |
| [UK DESNZ 2026 conversion factors](https://www.gov.uk/government/publications/greenhouse-gas-reporting-conversion-factors-2026) (published 2026-06-11, flat file republished July 2026) | Scope 1, 2 and 3 factors for fuels, UK electricity, transmission and distribution; a flat file for automated use. The 2026 electricity method cuts the data lag to one year and gives a much lower factor than 2025 | [Open Government Licence v3.0](https://www.gov.uk/government/publications/greenhouse-gas-reporting-conversion-factors-2026) | Yes |
| [NYC Local Law 97 coefficients](https://www.nyc.gov/assets/buildings/pdf/ll97_emissions.pdf) | Fixed per compliance period: electricity 0.000288962 tCO₂e/kWh and natural gas 0.00005311 tCO₂e/kBtu for 2024–2029; electricity 0.000145 for 2030–2034 | Law; from a DOB presentation, to be checked against 1 RCNY 103-14 | Yes, as a regulatory set |
| [WattTime](https://watttime.org/docs-dev/data-plans/) | Marginal operating emissions rate (MOER), real time and forecast | [Free terms](https://watttime.org/noncommercial-agreement/) bar redistribution and commercial use | No. A site may add its own key under its own agreement |
| [Electricity Maps](https://electricitymaps.com/free-tier) | Carbon intensity of consumed electricity for 200+ regions | Free tier for individuals and non-commercial use; commercial use is priced | No. Same as WattTime |
| Site’s own set | A utility’s published rate, a supplier disclosure, a district network’s factor | The site’s | Entered or imported by a person and accepted |

Not checked yet: European sets (EEA, AIB residual mix), Canada, Australia, and the IEA (commercially licensed). The library’s fault cards name MOER as their avoided-emissions basis; under the terms above Kelva cannot provide MOER by default, so the node labels what it actually used.

### Where the pack lives

In the Kelva repository as data files with a manifest per set, a digest and the licence text, updated only under an issue. Emission factors are not control content, so they do not belong in the library, and the ontology keeps tariff-like data out. A later split into its own repository stays possible.

### Hourly data, for what is coming

The GHG Protocol’s Scope 2 revision is not final. The consultation ran from 2025-10-20 to 2026-01-31; the direction published in 2026 has two market-based methods, one with hourly matching and deliverability, and a hierarchy that prefers the most precise free, public, credible location-based factor. A consolidated consultation is planned for Q2 2027 and the joint GHG Protocol and ISO standard for Q4 2028, with no effective date set ([summary](https://energy-solutions.co/articles/sub/ghg-protocol-updates-2026-scope2-scope3-accounting); [direction](https://alalea.com.tr/en/news/ghg-protocol-scope-2-two-methods-direction)). Every advisory read says the same thing: keep hourly consumption per site and grid region. The node already keeps 15-minute intervals forever by default, so the design only needs an hourly export with the grid region attached, and factor sets that can hold hourly rows.

## Views, reports, exports and agents

The ledger reaches people through the operator workspace, the one report shape and plain exports; agents read it and propose, people decide.

**Workspace views** (on the operator workspace note’s generated pages):

- Meter table, indented as a tree, with live demand, today and this month, and a quality strip per meter.
- Load profile and a day × hour heat map per meter or virtual meter.
- Energy by carrier, building, system and tenant space; energy use intensity; weather-normalized trend.
- Emissions by scope and method, with the factor set and edition always named on the figure.
- Avoided energy, emissions and cost on fault cases and demand event reports, with their basis.

### The energy pages

Decided (owner, 2026-12-21, AIO-342). The views above are three parts of the Energy tab of Site summary, which is the Energy page of Building since AIO-773 ([operator-workspace.md](operator-workspace.md), “Where each page lives”), joined by a fourth, Savings, at v0.14, and a page per meter, drawn in light and dark before their build. Each figure on them comes from an operation in the catalog (AIO-972), so a script or an agent reads what a person sees.

| Page | What it answers | What a person can do there | Issue |
| --- | --- | --- | --- |
| Overview | What energy decision is waiting, how this month compares, how much was measured | Open the row that needs it; nothing is settled from the list | AIO-975 |
| Meters | Every meter in its tree by carrier: now, today, this month, share, a quality mark per day, the state in words, and the unmetered remainder | Accept or correct proposed meter facts, through the site model’s draft | AIO-976 |
| One meter | When it used energy, when it peaked, and whether it ran high outside occupied hours | Set or clear the high-use limits | AIO-977 |
| Emissions | Each month’s figures, factors, measured share and revisions | Revise a month, seeing the figures before and after, with a reason | AIO-978 |
| Savings, v0.14 | What a change to the building saved, with its range ([energy-baselines.md](energy-baselines.md)) | Create, lock, adjust, revise or end a study | AIO-1007 |

- **Decisions, not alarms.** The Overview’s list holds what only energy work settles: proposed meter facts, a broken register, a month waiting to seal, a limit that needs review. Alarms stay on Attention; a high-use alarm is a link to it, never a second list.
- **The meter tree is a table in the page**, not a second navigation column. The place a person has selected filters it by what each meter serves.
- **A narrow scope never leaks a total.** A person who may not read every meter under a total or a remainder sees that it includes meters outside their access, and no number. The operation answers the same way, so a script or an agent learns no more.
- **Coverage comes first.** Under 95% measured (a guess), a period shows its measured part, says so, and is compared with nothing. A period is never compared with one of a different length without saying so.
- **One unit when carriers share a chart.** Electricity and fuel by month are drawn in the site’s energy totals unit, kWh or kBtu, and the chart names the heating value and its basis, gross or net; each carrier’s own table keeps its own unit.
- **Weather.** Gas per heating degree day leaves out months under 100 degree days (base 18 °C), where the ratio means nothing.
- **States drawn on purpose:** no meters yet, the first days, part of the data missing, the node offline, part of the site out of reach, and a person who may read but not change, who is told who can.
- **Landing.** People whose work is energy land here ([operator-workspace.md](operator-workspace.md), “Energy as a landing page”).

**Reports.** A monthly energy and emissions report in the one report document shape (AIO-225), citing the sealed revision it was drawn from.

**Exports.**

| Export | Horizon |
| --- | --- |
| Interval CSV with quality states, per meter | First release |
| Hourly consumption per meter with grid region, for market-based Scope 2 tools | First release |
| Green Button, utility interval file and bill import ([energy-baselines.md](energy-baselines.md), AIO-1003) | Next |
| [ENERGY STAR Portfolio Manager](https://portfoliomanager.energystar.gov/webservices/home/api/meter) monthly push: the meter API creates meters and posts consumption for properties a customer has shared; live use needs registration and DOE approval | Next |
| Haystack serving of meters and history | With FS-04 |

**Check alarms**, through the alarm service at default severity 3: register reset, unexplained drop or a rise too fast to be real, negative unmetered remainder, bill mismatch, stale meter. High use is raised at priority Low (“High-use check”).

**Agents** may read the ledger, explain a change in use, draft a report and propose meter facts. They may not accept a fact, choose a factor set, seal or revise a month, or mark readings invalid. These are people’s acts, recorded as such: accepting a fact, choosing a factor set and sealing or revising a month need Energy work, and marking readings invalid needs Mark history invalid ([settings-and-rights.md](settings-and-rights.md)).

**Runtime settings** (defaults in brackets): interval edge tolerance (2 min), rate sampling bound (60 s), degree-day bases (18 °C), month close delay (7 days), remainder tolerance (2%), bill tolerance (1%), blended rate per carrier (none), fiscal year start (January). The first two are in the History settings group, the fiscal year in Display and locale, the rest in Energy ([settings-and-rights.md](settings-and-rights.md)). The factor set per carrier and region starts from the site's country; choosing another is an act of Energy work with a record of its own, not a setting.

**Settings the energy pages and the high-use check add** (2026-12-21): the hold (60 min) and the warm-up before occupied hours (2 h), beside the energy settings above, and the energy totals unit (kWh or kBtu), a display setting of the site. The high-use limits are set per meter, are records and not settings, and have no default. The hour after which data is late, the 95 % coverage and the 100 degree days are constants in v0.11.1.

**Operations.** The ledger is read through one family in the operation catalog, which the workspace, the `kelva` tool and an agent’s energy tool share: the meter tree, intervals with quality, rollups, peaks, measured share, emissions months with every revision, and the high-use limits with their latest results. Its two acts, setting a limit and revising a month, are people’s acts (AIO-972). Each answer carries coverage and basis with the figure, and a read over too long a range is refused with a typed error: 35 days of 15-minute intervals, 400 days of hours, 10 years of days or months (guesses).

## Owner questions

Six choices changed the product’s scope or its open core line; the owner answered all six on 2026-12-19, each as recommended.

| # | Question | Recommendation | Status |
| --- | --- | --- | --- |
| 1 | When does metering arrive? | Meter facts, energy intervals with quality, virtual meters, interval and hourly exports, and location-based Scope 1 and 2 emissions in the first release (v0.12). Baselines, imports and Portfolio Manager after it. | Decided by the owner, 2026-12-19: core in first release (v0.12), as recommended |
| 2 | Is single-site measurement and verification open? | Yes: whole-building baselines and savings for one site are open; portfolio benchmarking stays reserved. FS-21 today reserves M&V, which clashes with “everything single-site open” and with the open demand response baseline. | Decided by the owner, 2026-12-19: open single-site M&V, as recommended |
| 3 | Does Kelva ship emission factors? | Yes: a public factor pack (eGRID, UK DESNZ, LL97) in the Kelva repository with each licence; licensed services only through a key the site holds. | Decided by the owner, 2026-12-19: ship a public factor pack, as recommended |
| 4 | Are monthly results sealed? | Yes: seal each month 7 days after it ends; corrections make a new revision with a reason; old revisions stay readable. | Decided by the owner, 2026-12-19: seal months, keep revisions, as recommended |
| 5 | Does the node compute market-based Scope 2? | No: it exports hourly consumption with the grid region; contracts and certificates are handled in a reporting tool. | Decided by the owner, 2026-12-19: no, export hourly data, as recommended |
| 6 | Which basis for avoided emissions on faults and demand events? | The location-based average by default; marginal only from a source the site supplies; the basis always named on the figure. | Decided by the owner, 2026-12-19: average, marginal if supplied, as recommended |

## Asks of other repositories, and build issues

The engine owes nothing for this feature; the library and ontology get four small, public asks; Kelva gets ten build issues, cut only after the note is accepted. Milestones below assume owner question 1 goes as recommended.

### Public asks, all filed on 2026-12-19

| To | Ask |
| --- | --- |
| Library | Close the fault card `emissions` block: a value list for `scope` and `method`, checked by the bundle lint, with the meaning of `"1\|2"` (one or the other, by fuel) against `"1+2"` (both). Correct `HX-0002` (`method: QUALITATIVE_ONLY`) and `PMP-0006` (`method: MEASURED_KWH_X_GRID_FACTOR`). |
| Library | Make the avoided-emissions basis a field (average, marginal, none) instead of prose, and mark any kg CO₂e per year figure as a population range with its source. |
| Library | 16 cards cite “Energy Impact Reference §4.4”, which is not in the repository: add it or cite a public source. |
| Library, as a comment on #292 | Each executable estimate names its energy carrier, and whether it is delivered thermal energy or input energy, with the efficiency inputs that convert one to the other; otherwise a host cannot apply a factor. |
| Ontology, as a comment on #37 | Meter facts for the `operations` module: role (billing, main, sub, check), direction (import, export, net), register versus interval value versus rate, register modulus, multiplier, grid region, with a mapping from Haystack `siteMeter`, `submeterOf`, `hisTotalized`, `import`, `export`. Brick has the meter classes and sub-meter relations, not these. |

Filed as [library #316](https://github.com/jscott3201/open-control-library/issues/316) (emissions block), [library #317](https://github.com/jscott3201/open-control-library/issues/317) (the 16 cards citing the missing reference; each will state its method or cite a public source), a request on [library #292](https://github.com/jscott3201/open-control-library/issues/292) (carrier per term and the thermal versus input basis; the library publishes terms and inputs as data, not executable estimates), and [ontology #52](https://github.com/jscott3201/open-control-ontology/issues/52) (meter facts, separate from #37). Nothing more is filed for these.

Stacks: nothing to file now. rusty-bacnet reads Accumulator objects; whether a client reads `Value_Before_Change` and `Logging_Record` to spot a reset is checked when the BACnet meter work starts. Typed Modbus meter decoding (32- and 64-bit values, word order, scale registers) belongs to rusty-modbus (#152); the driver that uses it is in v0.11.1.

### Kelva build issues (proposed)

| # | Issue | Project | Milestone |
| --- | --- | --- | --- |
| E1 | Meter facts in the site model: class, carrier, role, parent, serves, direction, multiplier, modulus, grid region, virtual, type approval, seal, last test date; Haystack tag mapping (builds on AIO-163) | Site model | v0.11.1 |
| E2 | `kelva-energy`: register-to-interval calculation with rollover, reset, replacement, spans and quality states | Site services | v0.11.1 |
| E3 | Bench: simulated meters with rollover, reset, replacement, gaps and a multiplier change; known-answer ledger goldens | Simulation bench | v0.11.1 |
| E4 | Virtual meters, unmetered remainder and the four check alarms | Site services | v0.11.1 |
| E5 | Rollups in site local time, periods, fuel heating value, degree days, energy use intensity | Site services | v0.11.1 |
| E6 | Factor set format, the public pack with licence check, site-defined sets | Site services | v0.11.1 |
| E7 | Emissions by scope and method, sealed months and revisions | Site services | v0.11.1 |
| E8 | Workspace: meter tree, load profile and heat map, energy and emissions views; split on 2026-12-21 into the operations (AIO-972, API and agents) and four pages (AIO-975 to 978) | Web workspace | v0.11.1 |
| E9 | Monthly energy and emissions report on the one report shape; interval CSV and hourly export | API and agents | v0.11.1 |
| E10 | Avoided energy, emissions and cost on fault cases and demand events (blocked by library #292) | Site services | none |

After the first release, unscheduled: Portfolio Manager push; refrigerant service records; a weather service source; allocation by area or share, with the statement per tenant and period; a marginal-emissions connector with the site’s key.

Added on 2026-12-21 (owner): E11, the high-use check (AIO-934, Site services, v0.11.1). Baselines and savings, with the import of utility files and bills, are built at v0.14 Savings, after v0.13 Link (moved up one by the owner on 2026-12-24): [energy-baselines.md](energy-baselines.md) is the design note, and AIO-931 is the parent of AIO-1001 to AIO-1007.

## Sources and what was not checked

**Repositories read 2026-12-19:** open-control-library `SCHEMA.md` (fault card front matter) and all 137 `faults/*/*/card.md` counted by script; [library #292](https://github.com/jscott3201/open-control-library/issues/292); open-control-ontology `docs/design/modules.md`, `third_party/Brick.ttl` (Brick 1.5.0) and [ontology #37](https://github.com/jscott3201/open-control-ontology/issues/37); rusty-bacnet Accumulator object and codecs; rusty-modbus codec; open-control-engine block list and `docs/execution-profile.md`; Kelva’s accepted notes on histories, site model, demand response and fault detection; feature map issues AIO-43 (FS-21), AIO-44 (FS-22), AIO-38 (FS-16).

**Pages opened:**

- GHG Protocol Scope 2 revision, secondary summaries (the primary 2026-10-16 status post was not opened): [Energy Solutions](https://energy-solutions.co/articles/sub/ghg-protocol-updates-2026-scope2-scope3-accounting), [Envolv](https://www.envolv.ch/en/insights/ghg-protocol-scope-2-consultation), [Alalea](https://alalea.com.tr/en/news/ghg-protocol-scope-2-two-methods-direction), [ASUENE](https://asuene.com/us/blog/ghg-protocol-scope-2-revision-2026-method-1-vs-method-2-and-what-executives-should-do-now)
- [EPA eGRID summary data](https://www.epa.gov/egrid/summary-data) and [eGRID home](https://www.epa.gov/energy/emissions-generation-resource-integrated-database-egrid)
- [NYC DOB LL97 emissions presentation](https://www.nyc.gov/assets/buildings/pdf/ll97_emissions.pdf) and [LL97 REC policy](https://www.nyc.gov/assets/buildings/pdf/ll97_recs_policy.pdf)
- [UK DESNZ 2026 conversion factors](https://www.gov.uk/government/publications/greenhouse-gas-reporting-conversion-factors-2026) and [EMA summary](https://www.theema.org.uk/new-defra-desnz-2026-greenhouse-gas-conversion-factors-released/)
- [WattTime data plans](https://watttime.org/docs-dev/data-plans/) and [noncommercial agreement](https://watttime.org/noncommercial-agreement/); [Electricity Maps free tier](https://electricitymaps.com/free-tier) and [terms of use](https://help.electricitymaps.com/en/articles/11513934-terms-of-use)
- [ENERGY STAR web services for providers](https://www.energystar.gov/buildings/resources-audience/service-product-providers/existing-buildings/benchmarking-clients/use-pm-web-services) and [meter API](https://portfoliomanager.energystar.gov/webservices/home/api/meter)
- [Project Haystack meters](https://project-haystack.org/doc/docHaystack/Meters) and [elec-meter](https://project-haystack.org/doc/lib-phIoT/elec-meter)
- [California SB 253, law-firm summary](https://www.mayerbrown.com/en/insights/publications/2026/08/california-climate-disclosure-laws-carb-finalizes-its-initial-rulemaking-resets-the-2026-deadline-and-previews-the-2027-framework) (CARB’s own page did not load). Context only: Scope 1 and 2 disclosure for companies over $1 billion revenue doing business in California, first reports in 2026; owners of Kelva sites may need the node’s numbers for it.

**Not checked:** the text of ASHRAE Standard 105 and ISO 50001/50006 (what was read of ASHRAE Guideline 14 and IPMVP is in [energy-baselines.md](energy-baselines.md)); eGRID’s licence statement and any hourly eGRID product; the LL97 rule text; the Portfolio Manager authentication model and terms; Electricity Maps’ API terms of service; European, Canadian and Australian factor sets; how BACnet meters in the field expose resets. All defaults in this note are proposals, not measurements.

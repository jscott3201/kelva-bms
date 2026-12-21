# Design note: energy baselines and savings for one site

Status: the owner answered all three owner questions on 2026-12-21, each as recommended. Design
only: nothing here is built, and every number marked as a guess is a starting value. Issue AIO-930.
It is built first after v0.12 First release (AIO-931) and takes the place of the outline that
[metering-energy-emissions.md](metering-energy-emissions.md) held under "Baselines and savings".
What is not marked as the owner's is the design lead's call.

## Summary

An energy manager names a change made to the building and the day it was made. The node then says
what the meter would have read without it, in the weather that actually came, and subtracts what it
did read. The answer is a saving with a range, or a plain statement that there is no clear change,
or no result with the reason.

- **One published method.** A regression of daily energy on outdoor temperature, fitted separately
  for occupied and unoccupied days. It is simple enough to check in a spreadsheet.
- **A range on every result**, at 90% confidence, corrected for the fact that one day resembles the
  day before. Without that correction the range is badly wrong, as the trials below show.
- **The baseline locks when the savings period begins.** A later refit is a new revision with a
  reason, and the old one stays readable.
- **People adjust, the node does not.** A new occupant or a new chiller is recorded by a person, with
  a basis, and shows as its own line.
- **Never a claim of compliance.** The report lists what a reviewer needs. It does not say that it
  conforms to ASHRAE Guideline 14 or to IPMVP.

Everything here runs on one site and works with AI off. It reads the ledger and writes to no
equipment.

## What it must never do

| Never | Because |
| --- | --- |
| Show a saving without its range, or from a baseline that failed its limits | A number alone reads as proof |
| Refit a baseline silently once the savings period has begun | The result would move with nobody deciding it |
| Predict for a day hotter or colder than the baseline ever saw | The line has no evidence there. A trial baseline of one season was at times wrong by many times the real use |
| Fill a missing day with an estimate and count it | A gap must not become a saving |
| Add a meter's saving to the avoided energy of the faults fixed behind it | They count the same energy twice |
| Say what caused a saving | The meter shows that use changed, not why |
| Name a tenant | People and agents who may not read tenant records read studies |

## The method

**Name:** weather baseline, method `daily-temperature`, revision 1. The name and revision are stored
with every result, so two nodes given the same days produce the same figures.

1. **Days.** Energy per site-local day from the ledger, with the day's mean outdoor temperature. A 23
   or 25 hour day is compared per hour and scaled to its own length.
2. **Two groups**, occupied and unoccupied days. A day is occupied when a schedule the meter follows
   has occupied time on it, holidays and one-off changes included. The meter follows the schedules
   the high-use check uses for it. A group with fewer than 20 days joins the other, and the
   result says so. 90 days hold about 26 weekend days, so a provisional baseline keeps its two groups.
3. **Shapes.** Flat; heating below a balance temperature; cooling above one; or both, with heating's
   balance temperature at or below cooling's. A meter whose carrier is gas, fuel or heat is never
   offered cooling. A shape whose slope has the wrong sign is refused.
4. **Balance temperatures** come from a fixed grid, 5 to 25 °C in steps of 0.5 °C, so there is no
   search that can end differently on another machine. At least 10 days (a guess) must lie beyond a
   balance temperature on its sloping side.
5. **Choice of shape.** For n days, a sum of squared errors SSE and k fitted numbers, balance
   temperatures included, each shape scores `n × ln(SSE / n) + k × ln(n)`, the Bayesian information
   criterion. The node takes the simplest shape within 2 of the lowest score. Between two of equal
   size it takes the lower score, then the lower balance temperature.
6. **Prediction.** For each counted day of the savings period, the line for its group at that day's
   temperature. The saving is the sum of the predictions less the sum of the measured energy, over
   the same days. It is never scaled up to days that were not counted.

**The same figures everywhere.** Sums run in day order, and the logarithm and square root come from
code in the build and not from the platform's mathematics library. The goldens are compared bit for
bit on both architectures.

**Monthly data.** A site with only bills gets the same shapes on energy per day of each bill, with
one group and at least 12 bills in a row that cover a year. Its result says "from monthly bills", and
its range is wider.

**Not for generation.** Solar or a generator is read from its own meter, not from this method. A
building with its own generation uses a virtual meter for what it consumed (import, plus generation,
less export). A meter that can read below zero for a day is refused with that advice.

**Left out of the first build:** hourly models, more variables such as production or guest nights,
results restated for a typical weather year, and simulation. Each can be a later revision or a second
named method. Comparing sites with one another is not part of this product.

## When there is no baseline

The node reports no number, and says which limit failed.

| Limit | Value | Basis |
| --- | --- | --- |
| Length | 12 months in a row for a final result; 90 days for a provisional one | Guideline 14-2014, 4.3.2.1 b; the owner, 2026-12-21 |
| Days measured | At least 90% in the baseline; missing days are listed | CalTRACK 2.2.1.2 |
| Fit | CV(RMSE) of 25% or less, on daily data | LBNL criteria, 2019 |
| Bias over the baseline | 0.5% or less | Guideline 14-2014, 4.2.10. This fit has none by construction, so a failure here means a fault in the arithmetic |
| Likeness from day to day | Lag-one correlation of the errors of 0.8 or less; 0.6 or less for a provisional result | The trials below |
| Temperature | A savings day counts only between the lowest and highest daily mean its group saw in the baseline | The trials below; stricter than Guideline 14-2014, 4.3.1 c |

A low R² is shown and refuses nothing: a building that hardly depends on weather has a low R² and an
excellent baseline.

**Provisional and final** (owner, 2026-12-21). From 90 days a study may show a provisional result. It
carries the word on every figure and in the report, meets the same limits as a final one and the
stricter one on likeness from day to day, and counts only days whose temperature the baseline has
seen. It becomes final only with a baseline of a full year, which is a new revision, and the page
shows both. The missing days must come from before the first measure, so in practice from imported
history.

## The range

**What is shown.** The saving, its 90% range, and one of three statements:

- **Saved**, when the whole range is above zero.
- **Used more**, when the whole range is below zero.
- **No clear change**, when the range includes zero. The figures stay visible beneath it (owner,
  2026-12-21).

A result whose range is wider than half the saving on either side also says "rough". Guideline
14-2014, 4.3.2.2 f puts its line at half, at 68% confidence; 90% is stricter.

**How it is worked out.** With n baseline days, m counted savings days, and p fitted numbers over
both groups:

```text
s²    = sum of squared errors over both groups / (n − p)
r     = correlation of each day's error with the next day's, only where both days exist;
        below zero counts as zero
v     = m + sum over the groups of  gᵀ (JᵀJ)⁻¹ g
half  = 1.645 × sqrt( s² × v × (1 + r) / (1 − r) )
range = saving − half  to  saving + half
```

J has one row for each baseline day of the group and one column for each fitted number: 1, the
degrees below heating's balance temperature, the degrees above cooling's, and for each balance
temperature how the line moves when it moves (the heating slope on days below it, minus the cooling
slope on days above it). g is the sum of the same row over the group's counted savings days. So m
stands for the scatter of the savings days, and the second part for how well the line is known at the
temperatures it is asked about.

**Why it must be corrected.** Errors come in runs: a cold week with an open door is seven bad days,
not seven separate ones. The factor with r counts independent days, as Guideline 14 does for the
baseline. This note applies the same count to the savings period too.

**Trials.** Synthetic buildings with a known saving of 8% and daily scatter of about 10%, run through
the method above, its choice of shape included. A 90% range should contain the true saving 90% of the
time. With one year before and one after, 4,000 runs for each row over buildings that heat, cool, do
both or do neither:

| Correlation from one day to the next | Range without the factor r | Range as above | Half-width, share of a year's use |
| --- | --- | --- | --- |
| 0.0 | 89% | 89% | 1.2% |
| 0.5 | 66% | 88% | 2.0% |
| 0.8 | 43% | 87% | 3.3% |
| 0.9 | 30% | 83% | 4.3% |

With a shorter baseline, a year after it, and 600 runs for each of four starting seasons, the worst
and best season:

| Baseline | Correlation | A common short form, v = m × (1 + m / n), days up to 2 °C outside counted | Range as above |
| --- | --- | --- | --- |
| 90 days | 0.0 | 67% to 82% | 86% to 89% |
| 90 days | 0.5 | 75% to 82% | 83% to 88% |
| 90 days | 0.8 | 71% to 75% | 75% to 80% |
| 180 days | 0.0 | 59% to 90% | 84% to 91% |
| 180 days | 0.5 | 67% to 83% | 85% to 87% |
| 180 days | 0.8 | 75% to 80% | 82% to 86% |

So the range carries how well the line is known, no day outside the baseline's temperatures counts,
and a provisional result is refused above 0.6. Resampling the errors in 14 day blocks, tried on full
years, did worse (64% to 85%) and is rejected.

Real buildings are harder than these trials: Lawrence Berkeley National Laboratory tested 69
commercial buildings and found that the usual methods, Guideline 14's included, report too narrow a
range, more so for hourly models than daily ones. So the page calls it "about 90%", and the report
says why. The range from monthly bills has not been tried at all; AIO-1004 tries it, and until it
holds, a result from bills shows its range as "not tested".

**What this means in practice.** With a year on each side and typical scatter, one site can show a
change of about 2 to 4% of its use. Smaller measures belong on a sub-meter, where they are a larger
share.

## Data it needs

- **Energy.** Any consumption meter with trusted intervals, virtual meters included. A day counts
  when at least 95% of it (a guess) is measured, or when a span contains it whole. Intervals that are
  broken, invalid or "reading not checked" are missing, as they are everywhere in the ledger.
- **History from before Kelva.** Most sites change something soon after they install a node, so a
  year of the node's own data comes too late. Imported history may be used, with its origin on the
  result. Import of utility interval files and bills is built together with baselines (owner,
  2026-12-21); logged readings come in through the history import (AIO-128).
- **Outdoor temperature.** One named point per baseline: a site sensor, or a weather service's data
  pushed in through an API-fed network (AIO-318). Baseline and savings period use the same point. A
  changed point needs a new revision that refits. If a site has two sources, the page shows how far
  apart they run, because a sensor in the sun invents savings.
- **Occupied days** as the schedules stood on each day, not as they stand now. For days before the
  node held schedules, a person states the weekly pattern and the holidays, which the study keeps as
  an input. Without it those days form one group.

### Import of utility files and bills

A person with Energy work picks the meter, the file, its unit and its time zone, and sees a preview
before anything is stored: the span, row counts, refused rows, and how it meets collected data.

- **Interval files** are Green Button XML or CSV with a mapping. **Bills** are entered by hand or as
  CSV: start and end date, amount, unit.
- Imported data fills gaps and never replaces a collected interval. It carries its origin and the
  import's id, and one act withdraws the whole import. A sealed month it touches gets a revision.
- **The join.** Where imported and collected data cover the same days, the two are compared. A step
  above 5% (a guess) stops a baseline that uses both from locking until a person accepts it with a
  reason. With no days in common the study says "join not checked", on the page and in the report.
- **Hostile files.** 32 MiB and 200,000 rows at most (guesses). XML is read as a stream with no
  external entity, no document type and a depth limit. A malformed file is refused with a typed error
  that names the row, and never stored in part. Account numbers, names and addresses in the file are
  not kept.

## The savings study

A person creates a **savings study** (prefix `es_`, registered by the issue that builds it). It holds:

- a name, the meter, the temperature point, and who created it;
- one or more **measures**, each with a description, the days it was carried out, and links to fault
  cases or work items;
- the baseline period, which ends before the first measure starts. The days of work itself count on
  neither side;
- the locked baseline: shape, coefficients, limits, the daily table it was fitted on, the list of
  missing days, method revision, and a digest of the inputs;
- adjustments;
- a result for each closed month and the total to date.

**One study at a time per meter.** Two studies over the same days on one meter would claim the same
energy twice, so the second is refused and offered as a measure inside the first. The result belongs
to all its measures together. A study on a sub-meter may run beside one on its parent; the parent's
page says so, and the two are never added.

**Locking.** The baseline can be refitted freely until the first measure starts or a person locks it,
whichever comes first. A study created after the measure started locks at its first fit. After that a
refit needs a reason, makes a new revision, and shows the total before and after. A month's result
follows the metering note's sealed months: it is sealed with the month, never changes, and a
correction is a new revision.

**Length.** A study runs until a person ends it. After 36 months (a guess) it asks whether the
baseline still describes the building. An ended study stays readable and takes no new months.

**Where it is kept.** A study is an operated record of the energy service: journaled with who and
why, in the bundle and the configuration export, and it moves no site revision. Its locked baseline
keeps its own daily table, so it can be repeated even where old intervals have been deleted. Its
tables arrive after the first frozen layout, so they come with a new layout number at a minor
version's first candidate and one forward conversion
([data-and-service-patterns.md](data-and-service-patterns.md)).

## Changes that are not the measure

A new occupant, added floor area, a new server room or longer hours change energy for reasons nobody
wants credited or blamed. A person records each as an **adjustment** with its dates, reason and basis,
in one of three forms:

1. **Leave the days out**, for a short event such as a flood. At most 25% of the days in a period, in
   line with Guideline 14-2014, 4.3.2.2 b.
2. **Take off a measured load**, when a sub-meter covers it. This is the best form, because nothing
   is assumed.
3. **Add or take off a fixed amount per day**, with the calculation in the reason.

The result shows the saving before adjustments, each adjustment on its own line, and the saving
after. The statement in words is about the saving after. A changed schedule needs no adjustment for
the split into occupied and unoccupied days, but the page asks whether longer hours were part of the
measure. An adjustment names the space or the equipment, never the tenant.

The node flags a likely change and never applies one: when the error runs to one side for 30 days (a
guess), or a published change to floor area, equipment or schedules falls inside the study, it asks.
This works without AI; an agent may add its reading to the question.

## Two baselines, two names

| | Weather baseline | Event baseline |
| --- | --- | --- |
| Question | What did a lasting change save? | What did a demand event reduce, for a few hours? |
| Method | Daily regression on temperature | The mean of the 10 earlier eligible weekdays, adjusted on the day ([demand-response.md](demand-response.md), AIO-170) |
| Measured in | kWh or fuel over months | kW over an event |
| Where shown | Site summary, Energy, Savings | The event report |

No screen, report or operation says "baseline" alone. Days with a demand event stay in a weather
baseline, since events are normal operation, and the study counts them.

Fault cases carry a third figure, **avoided energy**, worked out for one piece of equipment
(AIO-344). A study shows it beside the metered result for the cases it links, as "estimated at the
equipment", never added.

## What people and agents see

- **Savings**, a part of the Energy tab of Site summary. A list of studies with the statement in
  words, then one study: measured against predicted by month, the running total with its range,
  energy against temperature with both lines, adjustments, and "how this was worked out".
- **Before a study exists**, the page says how close the meter is: "214 of 365 days, no day above
  27 °C yet".
- **The report**, in the one report shape (AIO-225), holds the method and revision, the limits and
  how each was met, every missing or excluded day with its reason, coefficients, adjustments and the
  digest, so another person can repeat it. It exports the daily table as CSV.
- **Money and emissions** use the energy page's rules: one blended rate, and the average factor,
  labelled.
- **Rights.** Creating a study, locking, adjusting, revising and ending one need Energy work.
  Reading one needs the right to read its meter, its temperature point and every sub-meter in its
  adjustments. A person who may not read them all sees that the study exists, and no figure.
- **Agents** read studies through the energy operations, explain them, and may propose a study or an
  adjustment. They never create, lock, adjust, revise or end one, or import a file.

## When things go wrong

| Case | What happens |
| --- | --- |
| The meter is replaced or its multiplier changes | The ledger handles the epoch; a corrected fact makes a new revision |
| The temperature sensor fails in the savings period | Those days are left out and counted. Under 90% of a month measured, that month has no result |
| A summer hotter than the baseline year | Days past the range are left out and named: "11 days too hot to compare" |
| The node was off for a month | That month has no result; the total covers the months that have one and says how many |
| The clock is not trusted | No day closes and no month seals until it is |
| A restart during a fit | The fit is a job that runs again from the ledger; nothing half done is stored |
| A restore from a bundle | Studies come back as they were; months since the bundle are worked out again from the ledger |
| Imported history with a wrong unit | The join shows it as a step, and the baseline does not lock until a person accepts it |
| The meter or the temperature point is retired | The study ends with that as the reason and stays readable |
| Hostile or absurd input | Length, days, measures and studies are bounded; a value that is not finite is refused; a fit that cannot be solved is "no baseline", never a panic |

**Load.** A fit reads 365 rows and tries fewer than 1,000 shapes per group. It runs as a low-priority
job once a day at most for each study, off the control threads. At most 50 open studies on a node and
20 measures and 50 adjustments in each (guesses).

## How it is proved

Known answers on the bench: each shape with known coefficients; a year with a known saving of 8%, and
one with none; a year with a run of correlated errors; a summer beyond the baseline; a new load half
way; a gap of 20 days; a wrong unit in imported history; a building with no weather dependence; two
groups with 19 unoccupied days, which join, and with 20, which do not; days before the node held
schedules; a study created after its measure; and the 23 and 25 hour days.

The trials above become a repeatable check outside the gate, run on the product's own code: the range
must hold the true saving at least 80% of the time, up to a correlation of 0.8 for a year's baseline
and 0.6 for a shorter one. Before the feature is announced, it is run on public data from real
buildings.

## Owner questions

| # | Question | Answer |
| --- | --- | --- |
| 1 | Must a baseline cover a full year? | Decided 2026-12-21, as recommended: a year for a final result, and from 90 days a provisional one that counts only days whose temperature the baseline has seen |
| 2 | What should the page say when a saving is within its range of error? | Decided 2026-12-21, as recommended: "No clear change", with the figures beneath |
| 3 | Is import of utility interval files and bills built together with baselines? | Decided 2026-12-21, as recommended: yes. Without it a new site waits 90 days for a provisional result and a year for a final one |

## Build issues

Children of AIO-931, 1,000 to 3,000 lines each, in no milestone until a release after v0.12 exists.

| Issue | Piece | Project | Waits on |
| --- | --- | --- | --- |
| AIO-1001 | Weather baseline: daily table, shapes, limits, range, goldens | Site services | AIO-339 |
| AIO-1002 | Savings study: measures, locking, monthly results, sealing and revisions | Site services | AIO-1001, AIO-341 |
| AIO-1003 | Utility interval file and bill import, joined to collected data | Site services | AIO-128, AIO-341 |
| AIO-1004 | Bench buildings with known savings, and the check that the range holds | Simulation bench | AIO-1001, AIO-337 |
| AIO-1005 | Adjustments and the questions the node asks about changes | Site services | AIO-1002 |
| AIO-1006 | Operations and the savings report | API and agents | AIO-1002, 1003, 1005, AIO-972 |
| AIO-1007 | The Savings pages, drawn before they are built | Web workspace | AIO-1005, AIO-1006 |

## Sources and what was not checked

- ASHRAE Guideline 14-2014, clauses 4.2.8 to 4.2.11, 4.3.1, 4.3.2.1, 4.3.2.2 and Annexes B4 and D,
  read and restated in our own words. **A 2023 edition exists and was not read.** The clause numbers
  and limits are checked against it before the first build issue starts.
- IPMVP Generally Accepted M&V Principles (EVO, 2018) and Statistics and Uncertainty (EVO, 2014), by
  section.
- [LBNL, evaluation of methods to assess the uncertainty in estimated energy savings](https://eta-publications.lbl.gov/publications/evaluation-methods-assess-uncertainty):
  the abstract only.
- [LBNL, acceptance criteria and documentation for M&V, 2019](https://bies.lbl.gov/sites/default/files/AcceptanceCriteriaAndDocumentation%202019%2006%2030.pdf).
- [CalTRACK methods](https://caltrack-technical-documentation.readthedocs.io/en/latest/methods.html):
  data sufficiency and daily models.
- The Green Button schema was not read; its reader is designed when that issue starts.
- The trials are synthetic, with made-up buildings and weather. They test the arithmetic of the range
  and say nothing about real buildings.

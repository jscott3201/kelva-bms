# Design note: energy baselines and savings for one site

Status: the owner answered all four owner questions on 2026-12-21, each as recommended. Design
only: nothing here is built, and every number marked as a guess is a starting value. Issue AIO-930.
It is built at v0.14 Savings, after v0.13 Link (AIO-931), and takes the place of the outline that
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
  day before and for how little a short baseline knows. Without that the range is badly wrong, as
  the trials below show.
- **The baseline locks when the savings period begins**, or the study says "no baseline". From then on
  only a person refits it, as a new revision with a reason, and the old one stays readable.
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
| Ask for a tenant's name, or keep one that slipped in | People and agents who may not read tenant records read studies |

## The method

**Name:** weather baseline, method `daily-temperature`, revision 1. The name and revision are stored
with every result, so two nodes given the same days produce the same figures. Every figure in this
note is a constant and none is a setting, because a setting that loosens a limit would break the
table above. That covers the bounds, the join and the waits as well as the method; only the child
process's own limits are box settings, in the note that owns them. The figures that decide a result
belong to revision 1. A locked study keeps its method revision, and every later build carries each
revision that a study may hold.

1. **Days.** Energy per site-local day from the ledger, with the day's mean outdoor temperature. A day
   counts only when it is measured whole ("Data it needs") and is never scaled up for a missing part.
   A 23 or 25 hour day is fitted as its energy per hour times 24, and its prediction is scaled back
   to its own hours, so the saving is always against what the meter read.
2. **Two groups**, occupied and unoccupied days. A day is occupied when a schedule the study follows
   has occupied time on it, holidays and one-off changes included. A study starts with the schedules
   the high-use check uses for its meter and keeps its own list from then on. If a day of the
   baseline has neither a schedule nor a stated pattern, all days form one group. A group with fewer
   than 20 baseline days joins the other. The result says so in both cases. 90 days hold about 26
   weekend days, so a provisional baseline keeps its two groups. The lock fixes the groups. After it,
   a day of the savings period with neither a schedule nor a pattern is not measured, and is listed,
   unless the baseline has one group and needs neither.
3. **Shapes.** Flat; heating below a balance temperature; cooling above one; or both, with heating's
   balance temperature at or below cooling's. A meter whose carrier is gas, fuel or heat is never
   offered cooling. A shape whose slope has the wrong sign is refused.
4. **Balance temperatures** come from a fixed grid, 5 to 25 °C in steps of 0.5 °C, so there is no
   search that can end differently on another machine. At least 10 days must lie beyond a balance
   temperature on its sloping side. The site's degree-day base (18 °C) and the degree-day trend of the
   metering note are not used here.
5. **Choice of shape.** For n days, a sum of squared errors SSE and k fitted numbers, balance
   temperatures included, each shape scores `n × ln(max(SSE / n, (mean / 1,000,000)²)) + k × ln(n)`,
   the Bayesian information criterion, where `mean` is the group's mean daily energy. The floor keeps
   a perfect fit from asking for the logarithm of zero. The lowest score wins. Scores within
   0.000000001 of each other are a tie, which goes to the shape with fewer fitted numbers, then to the
   lower balance temperature, heating's first.
6. **Prediction.** For each counted day of the savings period, the line for its group at that day's
   temperature. The saving is the sum of the predictions less the sum of the measured energy, over
   the same days. It is never scaled up to days that were not counted.

**The same figures everywhere.** Sums run in day order, and the logarithm and square root come from
code in the build and not from the platform's mathematics library. The goldens are compared bit for
bit on both architectures.

**The figures shown with a fit.** Each is shown for each group, with that group's n, p and mean, and
for both together. The limits judge the figures for both together.

| Figure | Formula, over the baseline's days |
| --- | --- |
| Scatter, CV(RMSE) | `sqrt( SSE / (n − p) ) / mean`, where p is the count of fitted numbers |
| Bias, NMBE | `sum(measured − predicted) / ( (n − p) × mean )` |
| R² | `1 − SSE / sum( (measured − mean)² )`; 0 when the energy never varies |
| Likeness from day to day, r | The correlation of each day's error with the next day's, over the pairs where both days are in the baseline, across both groups; 0 when the errors never vary |

A baseline whose mean daily energy is zero is "no baseline: the meter used nothing".

**Not for generation.** Solar or a generator is read from its own meter, not from this method. A
building with its own generation uses a virtual meter for what it consumed (import, plus generation,
less export). A meter that can read below zero for a day is refused with that advice.

**Left out of the first build:** hourly models, more variables such as production or guest nights,
results restated for a typical weather year, and simulation. Each can be a later revision or a second
named method. Comparing sites with one another is not part of this product.

### A baseline from bills

A new site often has a year of bills and nothing finer. Such a baseline is method
`billed-temperature`, revision 1. One baseline never mixes bills and days.

**Which of the two.** With 365 days that pass the limits, the daily method is used. With fewer, and a
year of bills, the node proposes the bills, because they can give a final result and the days cannot.
The page shows both fits, and a person may choose the other until the lock; if nobody does, the lock
takes the proposed one. The study keeps which one was proposed and which was chosen.

- **Rows.** One for each bill: its energy divided by its days. It needs at least 12 bills in a row
  that cover at least 365 days, each of 25 to 35 days, with a known temperature on at least 90% of its
  days. An estimated bill is not a reading, so it breaks the row. The newest row that is long enough
  is used, and a person may pick a longer one, up to 36 bills.
- **Line.** The same four shapes and the same grid. A bill's heating column is the mean over its days
  of the degrees below the balance temperature, and its cooling column the mean of the degrees above.
  At least 3 bills must have 10 days or more beyond a balance temperature. The score, the tie rule and
  the refusals are the daily method's. All days are one group, since a bill mixes them.
- **Savings side.** Calendar months of the same meter's own whole days, never later bills. For a month
  with D counted days the prediction is D times the line at those days' mean columns. A site that
  goes on having only bills gets no study in this revision.
- **What it says.** "From monthly bills" on every figure. It reaches a full year, so it can be final.

### The baseline period

It is the latest 365 days that end the day before the first measure, or all the days there are when
there are fewer. A person may pick another until the lock, with a reason: up to 1,095 days, ending
at most 90 days before the first measure. The study keeps the reason, and the report names a period
that a person picked.

## When there is no baseline

The node reports no number, and says which limit failed.

| Limit | From days | From bills | Basis |
| --- | --- | --- | --- |
| Length | 365 days in a row or more for a final result; 90 for a provisional one | 12 bills in a row, 365 days | Guideline 14-2014, 4.3.2.1 b; the owner, 2026-12-21 |
| Days measured | At least 90% of the baseline's days; missing days are listed | Every bill in the row | CalTRACK 2.2.1.2 |
| Fit, CV(RMSE) | 25% or less | 15% or less (a guess) | LBNL criteria, 2019, for daily data |
| Bias | 0.5% or less | The same | Guideline 14-2014, 4.2.10. This fit has none by construction, so a failure here means a fault in the arithmetic |
| Likeness from day to day, r | 0.8 or less | Not judged: 11 pairs say nothing | The trials below |
| Temperature | A savings day counts only between the lowest and highest daily mean its group saw in the baseline | The same, over all days of the bills | The owner, 2026-12-21; stricter than Guideline 14-2014, 4.3.1 c |

The limits are the same for a provisional and a final result (owner, 2026-12-21). A low R² is shown
and refuses nothing: a building that hardly depends on weather has a low R² and an excellent
baseline.

**Provisional and final** (owner, 2026-12-21). From 90 days a study may show a provisional result, and
it carries the word on every figure and in the report. It becomes final only with a baseline of a full
year. That is a person's act and a new revision, and the page shows both. The added days must come
from before the first measure, so only imported history can supply them. A study whose measure falls
in the node's first year, with no import, stays provisional for good, and its page says so.

## The range

**What is shown.** The saving, its 90% range, and one of three statements:

- **Used less than predicted**, when the whole range is above zero.
- **Used more than predicted**, when the whole range is below zero.
- **No clear change**, when the range includes zero, its ends counted in. The figures stay visible
  beneath it (owner, 2026-12-21).

The first two say what the meter shows and not what caused it. If their range is wider than half the
saving on either side, they also say "rough". Guideline 14-2014, 4.3.2.2 f puts its line at half, at
68% confidence; 90% is stricter. "No clear change" never adds it, since it says as much already.

**How it is worked out, from days.** With n baseline days, m counted savings days, and p fitted
numbers over both groups:

```text
s²    = sum of squared errors over both groups / (n − p)
r'    = (n × r + 1 + p / 2) / (n − 4), held between 0 and 0.95
f     = (1 + r') / (1 − r')
v     = m + sum over the groups of  gᵀ (JᵀJ)⁻¹ g
t     = the 95th percentile of Student's t with max(3, n / f − p) degrees of freedom
half  = t × sqrt( s² × v × f )
range = saving − half  to  saving + half
```

J has one row for each baseline day of the group and one column for each fitted number. For a day at
temperature T, with heating slope a below balance temperature H and cooling slope b above C, a and b
both positive, the columns are:

| Fitted number | Column |
| --- | --- |
| Base | 1 |
| a | H − T where T < H, else 0 |
| H | a where T < H, else 0 |
| b | T − C where T > C, else 0 |
| C | −b where T > C, else 0 |

g is the sum of the same rows over the group's counted savings days. So m stands for the scatter of
the savings days, and the second part for how well the line is known at the temperatures it is asked
about. A shape whose JᵀJ cannot be inverted is not offered. The percentiles of t come from a table in
the build, with the degrees of freedom rounded down.

**Why three corrections.** Errors come in runs: a cold week with an open door is seven bad days, not
seven separate ones. `n / f` is the number of separate days that the baseline is worth, as Guideline
14 counts it, and this note applies the same count to the savings period. A short baseline also makes
r look smaller than it is, so r' puts back what it hides on average. And 90 days in runs may be worth
only a dozen, so t is wider than the 1.645 of a large sample.

**From bills**, with n bills, k fitted numbers and D counted days in each month j:

```text
s²    = sum of squared errors / (n − k)
v     = sum over the months of Dj²  +  gᵀ (JᵀJ)⁻¹ g
half  = the 95th percentile of t with n − k degrees of freedom × sqrt( s² × v )
```

J's rows are the bills, each column being the mean of the daily column above over the bill's days. g
adds up the months' rows, each times its D. There is no factor for likeness: a bill's mean already
holds its runs of days, and 12 bills cannot show whether one month resembles the next.

**Months and totals.** A month's range is worked out over its own counted days. Ranges are never
added: the total and its range are worked out afresh over all counted days so far, and the total to
date is sealed with each month.

**Trials.** Synthetic buildings with a known saving of 8%, run through the whole method above, its
choice of shape and its limits included. A 90% range should hold the true saving 90% of the time.

- **The generator.** Daily mean temperature is a yearly cosine around 12 °C that swings 13 °C either
  way, plus weather that carries 0.75 of each day's departure to the next. Energy is a base, a
  heating slope below 9 °C, a cooling slope above 15 °C or both, and 62% of that at weekends. The
  errors have a spread of 10% of mean use. "True likeness" is the share of one day's error that
  carries to the next, which the method does not know and has to estimate as r.
- **From days:** 4,000 runs a row, with a year of savings days after the baseline. A 90 or 180 day
  baseline starts in one of four seasons, and a year's baseline is of a building that heats, cools,
  does both or does neither. The table gives the worst and the best of the four rows. "Let through"
  is the share of runs with r at 0.8 or less.

| Baseline | True likeness | Let through | Range holds the true saving | Half-width, share of the predicted use |
| --- | --- | --- | --- | --- |
| 90 days | 0.0 | all | 88% to 91% | 2.3% to 2.6% |
| 90 days | 0.5 | all | 89% to 90% | 3.8% to 4.2% |
| 90 days | 0.8 | 87% to 95% | 87% to 90% | 6.3% to 7.4% |
| 180 days | 0.0 | all | 85% to 91% | 1.6% to 1.9% |
| 180 days | 0.5 | all | 88% to 90% | 2.7% to 3.2% |
| 180 days | 0.8 | 84% to 93% | 86% to 89% | 4.4% to 5.2% |
| A year | 0.0 | all | 91% | 1.2% to 1.3% |
| A year | 0.5 | all | 89% to 90% | 2.1% |
| A year | 0.8 | 66% to 85% | 88% | 3.4% to 3.5% |

- **From 12 bills:** 1,000 runs a row, for the four kinds of building. The range holds the true saving
  90% to 93% of the time at a true likeness of 0.0, 87% to 91% at 0.5 and 87% to 89% at 0.8, with
  half-widths of 1.5% to 4.2%.

So the page says "about 90%" for a provisional result, a final one and one from bills alike: over the
rows above, the average is 89%.

**Where it still fails.** At a true likeness of 0.9 the limit stops 95% or more of the year-long
baselines and only 28% to 55% of the 90-day ones, because so few days cannot show how alike they
are. In the runs it lets through, the range holds 78% to 81% of the time for 90 days and 66% to 75%
for longer baselines. From bills, which no such limit guards, it holds 82% to 87%. The report says
that the range is too narrow for a building whose errors run on for weeks. A range that ignores runs
of days altogether held the true saving 43% of the time for a year's baseline at 0.8. Resampling the
errors in 14 day blocks did worse than the formula (64% to 85%) and is rejected.

Real buildings are harder than these trials: Lawrence Berkeley National Laboratory tested 69
commercial buildings and found that the usual methods, Guideline 14's included, report too narrow a
range, more so for hourly models than daily ones. The report says so beside "about 90%".

**What this means in practice.** With a year on each side and typical scatter, one site can show a
change of about 2 to 4% of its use; with 90 days before, about 3 to 8%. Smaller measures belong on a
sub-meter, where they are a larger share.

## Data it needs

- **Energy.** Any consumption meter with trusted intervals, virtual meters included. A day counts when
  every interval in it is complete or integrated, or lies in a span that the day holds whole: the
  ledger's own rule for a complete day. A register loses nothing to a short outage that ends the same
  day. Intervals that are broken, invalid or "reading not checked" are missing, as they are
  everywhere in the ledger.
- **History from before Kelva.** Most sites change something soon after they install a node, so a
  year of the node's own data comes too late. Imported history may be used, with its origin on the
  result. Import of utility interval files and bills is built together with baselines (owner,
  2026-12-21); logged readings come in through the history import (AIO-128).
- **Occupied days** as the schedules stood on each day, not as they stand now. For days before the
  node held schedules, a person states the weekly pattern and the holidays, which the study keeps as
  an input.

### Outdoor temperature

One named point per study: a site sensor, or a weather service's data pushed in through an API-fed
network (AIO-318). Baseline and savings period use the same point, and changing it is a new revision
that refits.

- **A day's mean** is the mean of the point's 15-minute history rollups over the site-local day, each
  weighed the same. At least 90% of them must hold a good reading; otherwise the day has no
  temperature and is not measured. Nothing is filled in from the hours around a gap.
- **A sensor that has stopped.** A day on which the reading moves by less than 0.2 °C, or whose mean
  is under −60 or over 60 °C, has no temperature. Such days are listed as "temperature not
  believable".
- **The year before Kelva.** Its temperature comes in through the history import (AIO-128) onto the
  same point, from a file of the old system or of a weather service. The push of an API-fed network
  cannot fill it, because that road stamps each sample with the time it arrives
  ([driver-model.md](driver-model.md)).
- **Two sources.** A person may name a second point to compare with. The page then shows the mean and
  the largest difference of the daily means and the number of days compared, and marks a mean
  difference above 1 °C, because a sensor in the sun invents savings. It changes no result.

### Import of utility files and bills

A person with Energy work picks the meter, the file, its unit and its time zone, and sees a preview
before anything counts: the span, row counts, refused rows, and how it meets collected data.

- **Interval files** are Green Button XML or CSV with a mapping. An interval is 15, 30 or 60 minutes
  or a whole day; one longer than 15 minutes is a span in the ledger. **Bills** are entered by hand
  or as CSV: start and end date, amount, unit, and whether the bill was estimated. The amount is
  energy or volume, never money, and a cost column is not kept.
- **Where the rows live.** In the energy service's own tables in the node store, never in the history
  store. A history sample carries only a one-byte origin and is never taken back once it is sealed,
  and nothing is asked of the history store's first frozen layout. The ledger reads an imported row as
  an interval value where it has no collected one. A collected interval always wins.
- **One home for bills.** The bill check of the metering note reads these bills. Where a meter has
  none for a month it goes on reading the monthly entry on a manual point (AIO-326), which has no
  start and end date, so a baseline never uses it.
- **An import is a record** (`im_`): draft, accepted, withdrawn or expired. A draft's rows count for
  nothing. Accepting turns them all on in one transaction, so no import is ever half in. A draft
  nobody accepts expires after 24 hours. One draft may be open for a meter and five on the node.
  Withdrawing one takes a reason and turns all its rows off. Sealed months it touches get a revision
  either way. A locked baseline that used it stands, since it keeps its own daily table, and the
  page says "uses a withdrawn import" until a person refits it.
- **The join.** Where imported and collected data share whole days, the two are compared: the sum of
  the one over the sum of the other, over at least 7 common days, or over one whole bill. A ratio
  more than 5% from 1 stops a baseline that uses both from locking until a person accepts it with a
  reason. With fewer days in common, as on most new sites, the study says "join not checked", on the
  page and in the report. That stops no lock.

**A file is hostile until it is read.** The file comes in over the node's upload door, which the file
store brings (AIO-979): one raw body, its length stated, its sender's right checked first. It has a
limit of its own there, 32 MB. It is not an attachment and is never kept. It waits in the door's
incoming directory, which is emptied at start, and is deleted when the parser has answered. The parser
runs in the short-lived child process with no network that
[supervision-recovery.md](supervision-recovery.md) sets ("Untrusted heavy work"; owner, 2026-12-20,
AIO-544), and only checked rows come back.

| Bound (all are guesses) | Value |
| --- | --- |
| The child | 512 MB of memory and 60 s, that note's defaults |
| File | 32 MB as sent. A zip or any other packed file is refused, with "unpack it first" |
| Rows | 200,000 in a file; 1,000,000 kept on a node, drafts and withdrawn imports counted. An expired draft gives its rows back |
| CSV | 64 columns, 4 KiB a line, 256 bytes a field |
| XML | 32 levels deep, 256 bytes of text in an element that is read. A document type, an external entity or an entity of its own is refused |
| Values | Finite and not negative. An end in the future, or a start more than 10 years back, is refused |
| Time | Bills must not overlap. An interval given twice with one value counts once; with two values the file is refused |
| Local times | The skipped hour is refused, and the repeated one is placed by row order and marked (T5 in [units-locale-time.md](units-locale-time.md)) |
| Sent again | A file with the digest of an accepted import of the same meter is refused, and the answer names that import |

A refusal is a typed error that names the row and the field, never what stood in it. Account numbers,
names and addresses never leave the child.

## The savings study

A person creates a **savings study** (prefix `es_`, registered by the issue that builds it). It holds:

- a name, the meter, the temperature point, the schedules it follows, and who created it;
- one or more **measures**, each with a description, the days it was carried out, and links to fault
  cases or work items;
- the baseline period, which ends before the first measure starts. The days of work itself count on
  neither side;
- the locked baseline: shape, coefficients, limits, the daily table it was fitted on with each day's
  energy, temperature and group, the list of missing days, method and revision, the schedules and
  their revisions, the imports used, and a digest of the inputs;
- adjustments;
- a result for each closed month and the total to date.

**One study at a time per meter.** Two studies over the same days on one meter would claim the same
energy twice, so the second is refused and offered as a measure inside the first. The result belongs
to all its measures together. A study on a sub-meter may run beside one on its parent; the parent's
page says so, and the two are never added.

**States.** A study is in one of four, and "first measure" means the first day of the earliest one:

| State | What the daily task does | How it leaves |
| --- | --- | --- |
| **Open**: the first measure has not started | Refits from the days so far and shows how close the meter is | A person locks it, or the first measure starts |
| **Locked** | Works out the day and the running total. It never touches the baseline | A person ends it |
| **No baseline**: the first measure has started and nothing could lock | Nothing. It says what is missing | A person locks it, moves a measure not yet done to a day ahead, or ends it |
| **Ended** | Nothing | Never |

- **A lock needs a fit that passes every limit**, and no join more than 5% off that a person has not
  accepted. "Join not checked" does not stop it. This holds for the node, for a person, and for the
  way out of "no baseline".
- **When the first measure starts**, the node locks the latest fit if it can. If not, the study goes
  to "no baseline" with the reason, and nothing the clock does ever fits it again. A node that was
  off that day does this first when it is back. A study created after its measure started takes this
  step at once.
- **Out of "no baseline"** only by a person's act with a reason, after an import, an accepted join
  or a corrected meter fact. The fit uses only days before the first measure, whenever it is made.
- **Work that was put off.** In an open study a person moves the first measure freely. Once locked, it
  can move to a later day with a reason: the baseline stays, the days in between count on neither
  side, and closed months get a revision. A study with no baseline goes back to open only when a
  person moves its first measure, with a reason, to a day still ahead.
- **A refit of a locked study** is a person's act, needs a reason, and is a new revision. It is also
  the only way to change the temperature point, the schedules followed or the baseline period, to
  move the first measure to an earlier day, or to go from provisional to final. A change to the
  high-use check's list, or to a schedule itself, moves no baseline: a savings day is judged by the
  study's own list as those schedules stood on that day.
- **What a refit does to months.** Every closed month of the study is worked out again and gets a new
  revision, so one total never mixes two baselines. The page shows the total before and after, and the
  earlier revisions stay readable.

A month's result follows the metering note's sealed months: it is sealed with the month, never
changes, and a correction is a new revision.

**Length.** A study runs until a person ends it. After 36 months (a guess) it asks whether the
baseline still describes the building. An ended study stays readable and takes no new months.

**Where it is kept.** Each table's kind, in the terms of
[data-and-service-patterns.md](data-and-service-patterns.md):

| Table | Kind |
| --- | --- |
| Study, with its measures and state | Ledger record: named transitions and an end, in the bundle only, not in the configuration export |
| Baseline revision, with its daily table | Content revision, `es_…/b/n` |
| Month result, with the total to date | Content revision, `es_…/m/<month>/n` |
| Adjustment | Ledger record, `es_…/a/n` |
| Import, `im_` | Ledger record |
| Rows and bills of an accepted import | Append-only log, by import and ordinal. An expired draft's rows are deleted, since they never counted |
| An open study's latest fit, and the days since the last closed month | Derived |

A locked baseline can be repeated even where old intervals have been deleted. The tables arrive after
the first frozen layout, so they come with a new layout number at a minor version's first candidate
and one forward conversion.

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
after. The statement in words is about the saving after. An adjustment moves the range and does not
widen it, and the page says that the range does not cover an error in the adjustment itself. A changed
schedule needs no adjustment for the split into occupied and unoccupied days, but the page asks
whether longer hours were part of the measure.

**No tenant in the words.** The reason and basis fields say "name the space or the equipment, not the
tenant or a person". Words can slip through, and studies are never deleted, so a passage in the words
of an adjustment, a measure or a refit can be blanked, with one act that reaches every revision. Those
words are also the evidence for a saving that moved, so blanking needs Administer access and a reason,
as erasing a tenant's name does, and takes out only the passage asked for. What stays is the rest of
the words, a mark where the passage was, the dates, the form, the figures, who wrote it, and who
blanked it, when and why. A result's digest covers dates, form and figures and never the words, so
blanking changes no digest. A report already downloaded and a bundle already made are out of reach,
and the act says so.

The node flags a likely change and never applies one: when the error runs to one side for 30 days (a
guess), when a published change to floor area, equipment or schedules falls inside the study, or when
the site joins or leaves a demand response program or has a demand event in it, it asks. This works
without AI.

## Three baselines, three names

| | Weather baseline | Event baseline | Recorded baseline period |
| --- | --- | --- | --- |
| Question | What did a lasting change save? | What did a demand event reduce, for a few hours? | How far is this equipment from how it once ran? |
| Method | Regression on temperature, from days or bills | The mean of the 10 earlier eligible weekdays, adjusted on the day ([demand-response.md](demand-response.md), AIO-170) | The baseline comparison of eight fault rules ([fault-detection.md](fault-detection.md)) |
| Measured in | kWh or fuel over months | kW over an event | The rule's own figure |
| Where shown | Site summary, Energy, Savings | The event report | The fault case |

No screen, report or operation says "baseline" alone. Days with a demand event stay in a weather
baseline, since events are normal operation, and the study counts them.

Fault cases carry a third figure, **avoided energy**, worked out for one piece of equipment
(AIO-344). A study shows it beside the metered result for the cases it links, as "estimated at the
equipment", never added.

## What people and agents see

- **Savings**, a part of the Energy tab of Site summary. A list of studies with the statement in
  words, then one study: measured against predicted by month, the running total with its range,
  energy against temperature with both lines, adjustments, and "how this was worked out". When r is
  above 0.6 the page says beside the range: "this building's errors run on for days, so the true range
  may be wider".
- **Before a study exists**, the page says how close the meter is: "214 of 365 days, no day above
  27 °C yet".
- **The report**, in the one report shape (AIO-225), holds the method and revision, the limits and
  how each was met, every missing or excluded day with its reason, coefficients, adjustments and the
  digest, so another person can repeat it. It exports the daily table as CSV.
- **Money and emissions** use the energy page's rules: one blended rate, and the average factor,
  labelled.
- **Rights.** Creating a study, locking, adjusting, revising and ending one, importing and
  withdrawing a file, and accepting a join need Energy work. Blanking words needs Administer access.
  Reading one needs the right to read its meter, its temperature point and every sub-meter in its
  adjustments. A person who may not read them all sees that the study exists, and no figure.
- **Agents** read studies through `kelva_energy` and the savings report through `kelva_reports`,
  explain them, and may propose a study or an adjustment ([agent-tools.md](agent-tools.md), "The
  roads"). They never create, lock, adjust, revise or end one, import or withdraw a file, accept a
  join or blank words.

## When things go wrong

| Case | What happens |
| --- | --- |
| The meter is replaced or its multiplier changes | The ledger handles the epoch; a corrected fact makes a new revision |
| The temperature sensor fails in the savings period | Those days are not measured. Under 90% of a month's days measured, that month has no result |
| A summer hotter than the baseline year | Days past its temperatures are left out and named: "11 days too hot to compare". They were measured, so they do not count against the 90%; with under half a month's days left to count, the month has no result |
| The node was off for a month | That month has no result; the total covers the months that have one and says how many |
| The clock is not trusted | No day closes, no month seals and no study locks until it is |
| A restart during a fit | The energy service fits again from the ledger; nothing half done is stored. A fit a person asked for is a job (`jb_`), which ends as failed and is asked for again |
| A restart while a file is read or accepted | The file is gone and nothing counts; or the draft is whole and still waits; or the import is accepted whole |
| A restore from a bundle | Studies come back as they were; months since the bundle are worked out again from the ledger |
| Imported history with a wrong unit | The join shows it as a step, and the baseline does not lock until a person accepts it. If the first measure starts meanwhile, the study says "no baseline" |
| The meter or the temperature point is retired | The study ends with that as the reason and stays readable |
| Hostile or absurd input | Length, days, measures and studies are bounded; a value that is not finite is refused; a fit that cannot be solved is "no baseline", never a panic |

**Load.** A fit reads at most 1,095 rows and tries fewer than 1,000 shapes per group. The energy
service fits each open study once a day, as low-priority work off the control threads. A person may
ask for a fit at any time, one at once for the node. At most 50 studies that are not ended on a node,
and 20 measures and 50 adjustments in each (guesses).

## How it is proved

**Known answers on the bench:** each shape with known coefficients, a flat meter with no scatter at
all included; a year with a known saving of 8%, and one with none; a year with a run of correlated
errors; a summer beyond the baseline; a new load half way; a gap of 20 days; a wrong unit in
imported history; a building with no weather dependence; two groups with 19 unoccupied days, which
join, and with 20, which do not; days before the node held schedules; 12 bills with a known saving,
11 bills, and 12 with an estimated one; and the 23 and 25 hour days.

**The owner's decisions, one test each:**

- A baseline of 90 days gives a provisional result and one of 89 days none.
- A day outside the baseline's temperatures is left out and named, for a provisional and for a final
  result.
- 364 days stay provisional; 365 become final only by a person's act.
- A range that ends exactly at zero is "No clear change", and one just above it is "Used less than
  predicted".

**Locking:** a refit without a reason is refused; a person's lock on a fit that fails a limit is
refused; a study whose join was not checked locks; a savings day with no schedule regroups nothing;
a locked study's first measure moved to a later day; a first measure that starts with a failed
limit, with an unaccepted join, and with the node off, each ends in "no baseline" and no later day
changes it; a locked study's baseline is the same bit for bit after a year of daily tasks; a change
to the high-use check's schedules moves nothing; a second study on one meter is refused.

**Hostile files:** an external entity, a document type, 33 levels, a file over the limit, a row
bomb, a field that never ends, a zip, a file cut off half way, a child killed in the middle, a
restart while a draft waits and while one is accepted, the same file twice, overlapping bills, both
daylight saving hours, and values that are negative, not finite or in the future. The XML and CSV
readers are fuzz targets of suite S2 ([threat-model.md](threat-model.md)).

**The trials** become a repeatable check outside the gate, in the simulation bench (AIO-1004), run
on the product's own code with 4,000 runs a row or more. Over the rows with a likeness of 0.8 or
less, the range must hold the true saving 87% to 93% of the time on average, and in no single row
less than 83%. The rows from bills are held to the same bar by themselves, with 4,000 runs each
where this note's had 1,000. AIO-1004 also runs the method on public data from real buildings before
the feature is announced.

## Owner questions

| # | Question | Answer |
| --- | --- | --- |
| 1 | Must a baseline cover a full year? | Decided 2026-12-21, as recommended: a year for a final result, and from 90 days a provisional one that counts only days whose temperature the baseline has seen |
| 2 | What should the page say when a saving is within its range of error? | Decided 2026-12-21, as recommended: "No clear change", with the figures beneath |
| 3 | Is import of utility interval files and bills built together with baselines? | Decided 2026-12-21, as recommended: yes. Without it a new site waits 90 days for a provisional result and a year for a final one |
| 4 | Does a final result also leave out days hotter or colder than anything its baseline saw? | Decided 2026-12-21, as recommended: yes, and it names them |

## Build issues

Children of AIO-931, 1,000 to 3,000 lines each, in v0.14 Savings, the release after v0.13 Link (owner, 2026-12-22; moved up one by the owner on 2026-12-24).

| Issue | Piece | Project | Waits on |
| --- | --- | --- | --- |
| AIO-1001 | Weather baseline from days and from bills: tables, shapes, limits, range, goldens | Site services | AIO-339 |
| AIO-1002 | Savings study: measures, the four states, monthly results, sealing and revisions | Site services | AIO-1001, AIO-341 |
| AIO-1003 | Utility interval file and bill import through the child process, joined to collected data | Site services | AIO-128, AIO-341, AIO-544, AIO-979 |
| AIO-1004 | Bench buildings with known savings, the trials, and the run on real buildings | Simulation bench | AIO-1001, AIO-337 |
| AIO-1005 | Adjustments and the questions the node asks about changes | Site services | AIO-1002 |
| AIO-1006 | Operations and the savings report | API and agents | AIO-1002, 1003, 1005, AIO-972 |
| AIO-1007 | The Savings pages, drawn before they are built | Web workspace | AIO-1005, AIO-1006 |

## Sources and what was not checked

- ASHRAE Guideline 14-2014, clauses 4.2.8 to 4.2.11, 4.3.1, 4.3.2.1, 4.3.2.2 and Annexes B4 and D,
  read and restated in our own words. **A 2023 edition exists and was not read.** The clause numbers
  and limits are checked against it as the first step of AIO-1001, before any code.
- IPMVP Generally Accepted M&V Principles (EVO, 2018) and Statistics and Uncertainty (EVO, 2014), by
  section.
- [LBNL, evaluation of methods to assess the uncertainty in estimated energy savings](https://eta-publications.lbl.gov/publications/evaluation-methods-assess-uncertainty):
  the abstract only.
- [LBNL, acceptance criteria and documentation for M&V, 2019](https://bies.lbl.gov/sites/default/files/AcceptanceCriteriaAndDocumentation%202019%2006%2030.pdf).
- [CalTRACK methods](https://caltrack-technical-documentation.readthedocs.io/en/latest/methods.html):
  data sufficiency and daily models.
- The Green Button schema was not read; AIO-1003 starts with it.
- The trials are synthetic, with made-up buildings and weather. They test the arithmetic of the range
  and say nothing about real buildings. They were run with a script outside this repository, so the
  figures stand unreproduced until AIO-1004 builds the generator here.
- The real-building run belongs to AIO-1004.

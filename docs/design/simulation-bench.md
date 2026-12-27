# Simulation bench

Design note for AIO-212, accepted by the owner on 2026-12-19, and amended on 2026-12-20 with the
gate plant's physics and the v0.5.1 fault set (AIO-213, AIO-214), and on 2026-12-20 with the
Haystack lane ([haxall-bench.md](haxall-bench.md)), and on 2026-12-24 with the fidelity plant's
FMU (AIO-222) and the operator's day (AIO-1162). The full recommendation, with the
candidates compared and the sources checked, is the bench tooling document, kept with the design
project. Built so far: the clock port (`clock` in `kelva-base`) and the first simulated BACnet device
(`bench/crates/kelva-bench-device`). The plants, the adapter and the runs are not.

No real building is part of the release plan (owner, 2026-12-23, AIO-1137), so every release, v0.12 First release included, is proven on this
bench. The run that v0.12 needs is in [performance-budget.md](performance-budget.md), "The run of the first release", and the program that serves a whole building for it, from recorded data too, is [building-simulator.md](building-simulator.md). No real controller and no building management system (BMS) are used, for v0.12 either: the bench is simulation and test servers only.

**Amended by [device-onboarding.md](device-onboarding.md) (AIO-871, design lead, 2026-12-21).** The bench onboarding measurement (AIO-530) runs on the gate plant: the plant's ground truth of each point's class, owner and feeds is a bench file the node never reads, and a bench command scans, lets the proposers run and compares. It reports coverage, accuracy and review actions left per thousand points, with relations proposed against needed, for AI off; a later issue adds an AI-on run from v0.11 with points covered per labelled example. The gate plant is small and no person is timed, so the figures say nothing about site scale or review time.

## Decisions

| Decision | Follow-up issues |
| --- | --- |
| Two plants behind one adapter: a Rust gate plant on every pull request, and a Modelica Buildings FMU as the fidelity plant, nightly and by hand. | AIO-213, AIO-222, AIO-221 |
| The node reads monotonic and civil time through one clock port. A simulated clock exists only in test and bench builds. The gate refuses it in a release build, and a clock read around the port in the code. | AIO-244, AIO-361 |
| The bench lives in this repository under `bench/`. | AIO-74, AIO-213 |
| v0.5.1 claims a pipeline proof on physical signals: the first set of eight fault rules opens cases on the gate plant and stays quiet on fault-free days and near misses. Detection sensitivity waits for the fidelity plant (owner, 2026-12-20). | AIO-213, AIO-495, AIO-214 |
| One scripted operator's day grows with the releases. The closing tests of v0.5.2, v0.6, v0.8.1, v0.9, v0.11 and v0.12 play it, from v0.11 with the assistant off and on (owner, 2026-12-24). | AIO-1162, AIO-526, AIO-528, AIO-529, AIO-764, AIO-765 |
| The fidelity plant also produces closed-loop evidence: a sequence that moves a setpoint other equipment follows needs a bench receipt before promotion, by default, and a site may waive it (owner, 2026-12-20). The sequence deployment note, "Closed-loop bench evidence", defines the receipt. | AIO-221, AIO-500, AIO-501 |

The BOPTEST web service, its BACnet proxy and Spawn of EnergyPlus are not used for v0.2 to v0.11.2.
The BOPTEST worker image is pinned to x86-64, its proxy serves a whole building as one device, and
Spawn ships Linux x86-64 and Windows binaries only. BOPTEST's test case, point list and KPI
definitions are reused.

## The two plants

- **Gate plant.** One air handler and five VAV boxes with first-order zone, coil, damper and fan
  responses, written in Rust (AIO-213). Runs in the gate on x86-64 and 64-bit ARM Linux with no
  Docker, Python or C toolchain. It proves the node's behaviour, not the building's sensitivity to
  a fault, but its signals must be physically consistent, because the library's fault rules
  compare them through balances. See "The gate plant's physics".
- **Fidelity plant.** BOPTEST's `multizone_office_simple_air` Modelica source (5-zone VAV with
  reheat, Guideline 36 hardwired points, its own baseline control) as an FMI 2.0 co-simulation
  FMU, stepped by a Rust host on the `fmi` crate. Plan on the FMU that BOPTEST ships (design lead,
  2026-12-24); see "The fidelity plant's FMU".
- **Closed-loop receipts.** The fidelity host can run one program revision with its outputs written
  to the plant, beside a run of the plant's own baseline control over the same windows, and write
  the receipt that the promotion check reads (sequence deployment note). A receipt holds for one
  set of parameters, and most sites tune some, so most receipts come from an integrator's own run:
  one command runs a program revision on the plant, beside the baseline, and writes the receipt
  (AIO-501). A nightly run covers the routines Kelva supports. A program for equipment the plant
  does not model cannot get a receipt; the site's waiver, with that reason, is the way then. The receipt's KPIs follow BOPTEST's definitions of energy and thermal and CO2
  discomfort, plus zone airflow shortfall and how often each override and branch acted.

## The fidelity plant's FMU

The first plan was to compile the model with the OpenModelica image that the engine pins. On
2026-12-24 the Open Control Engine project reported its trial with version 1.25.1: the model
compiles only with one large file built without optimisation, and the FMU loads but does not
initialize at any of four start days. So the plan is the ready built `wrapped.fmu`. AIO-222 measures
it, and tries OpenModelica once more with the image that the engine pins by then, because only that
way gives an FMU for Arm.

- **x86-64 Linux only.** Its one binary is for that platform and needs `libgfortran.so.4`, an
  old runtime library. The host therefore runs in an x86-64 container image that brings the library;
  BOPTEST's own worker takes it from Ubuntu 20.04. The recipe of the image is in `bench/fidelity/`,
  on a base image pinned by digest (AIO-221). The one command that writes a receipt builds it on the
  integrator's own machine at its first run and then fetches the FMU, so Kelva publishes neither.
  Nothing of the gate, the gate plant or the runs of v0.12 needs the FMU, so those stay on both
  architectures. On an Arm machine a receipt needs an x86-64 machine or emulation, which nobody has
  tried.
- **Fetched, never committed.** The bench names the repository, the path, the commit and the SHA-256
  of the file, and refuses another file. On 2026-12-24 these were `ibpsa/project1-boptest`,
  `testcases/multizone_office_simple_air/models/wrapped.fmu`, commit
  `e25894864610548f3f1b3be517f73efb83752b22` and
  `27da2cf751bdfa5d3f55ffc29151bebeba04a2f3c151b3ac8a91f084e966afe0`. A receipt's plant source hash
  is this SHA-256.
- **One instance in a process, and no saved state.** The FMU declares both, so a baseline and a
  candidate run in two processes, each with its own warm-up.
- **A sensor fault does not reach the model's own control.** The FMU takes 29 overrides, all of
  setpoints and of actuator, fan and pump signals, and none of a sensor. So a bias added to a reading
  is seen by the node and not by the loops inside the model, and the plant does not move as a building
  would. Every run with a sensor fault therefore switches the model's loops off through the overrides
  and drives the model with the bench's own loops (AIO-1248), which act on the faulted readings; its
  fault-free twin runs the same way. A case that asks for a fault this plant cannot apply is refused
  before the run.
- **Which control is the baseline.** In a run on the bench's own loops these take the place of the
  model's control: a slot that is relinquished falls back to them, and the fault-free twin is the
  baseline. A receipt injects no fault and keeps the model's own control as its baseline.
- **A stuck actuator** is an override. The model then shows the overridden signal where the command
  was, so the adapter serves the command from the signal in front of the override block, which the FMU
  lists as a local variable. That signal is the model's own control. While a higher slot holds the
  point, or the bench's own loops run, the command that the adapter serves is theirs.
- **Points that the adapter derives.** The FMU has no fan status, and the supply air temperature reset
  reads one. The adapter derives the supply fan status from the fan's modelled flow, by a threshold in
  the bench binding, and the receipt says so. A fault of the fan's proof does not run on this plant,
  because a derived status always agrees with the flow. The resets also count requests, and a partial
  count is no evidence for promotion. The FMU lists the cooling loop output and the airflow setpoint of
  all five zones as local variables, the setpoint as a share of the nominal flow; the adapter serves
  both, from the bench's own loops where those run. AIO-222 checks that they can be read in a run.
- **Not in the model's points:** overrides of the chilled and hot water supply temperatures. Those
  gate scenarios do not run on it, and a program that writes one of the two gets no receipt.

## The adapter and the devices

- Each controller is its own BACnet device on rusty-bacnet: the air handler controller, each VAV
  controller and the plant controller, with their own instance numbers, object lists and units.
- The model's own control plays the field controllers' logic. A value in a priority slot above
  the controller's own becomes a model override; when every such slot is relinquished, the
  model's control takes over again, or the bench's own loops in a run that uses them. A baseline run
  is a run with no writes.
- One format of fault script serves both plants. The gate plant takes every fault through its override
  inputs, those of a sensor too, because its loops act on the readings: a fault put on the served value
  alone would leave the plant undisturbed. A reading that a dropout takes away is missing in the plant
  too, and the adapter then gives no answer for the point, or its last value with the fault flag. Only a
  wholly silent device is the adapter's alone. The fidelity plant runs those that its FMU can take (the
  section above), and its sensor faults are put on in the adapter (design lead, 2026-12-27). Faults inside
  the equipment,
  such as a fouled coil, have no plant yet: the gate plant does not model them, the ready built FMU
  has no input for them, and nothing proves them. Its parameters are fixed for a run, so at most a
  fault that lasts the whole run could be set before the start; AIO-222 checks whether one can.
- Serving the gate plant as devices is AIO-495, and the fault script that switches faults on and off at
  simulated times is AIO-1302. A fault script names faults and times only, never a rule or an
  expected result.
- The plant steps with the clock, whatever its devices do. A device that starts late, comes back after a
  stop or is replaced under another instance number serves the values of the step that is current then,
  and the others do not notice. What is served is a BACnet REAL, so it equals the plant's value rounded
  to 32 bits.
- The BMS stand-in is three pieces: the export device (AIO-150, v0.7), the scripted writer
  (AIO-496, v0.6) and a recorded Haystack grid (AIO-497, v0.12). They, the schedule controller
  (AIO-86) and the billing meter (AIO-168) sit on the same segment and the same clock.
- Haystack has its own lane ([haxall-bench.md](haxall-bench.md)): a pinned Haxall release runs
  nightly as the interop target and conformance oracle, in real time, and a Rust replay double in
  `bench/crates` stands in for it on every pull request. AIO-422 to AIO-424 land at v0.11, before
  the Haystack driver, and the scenarios (AIO-425) at v0.12. Haxall is a test server, not a BMS
  stand-in: it runs on wall time and never sits on this segment. The recorded grid above (AIO-497)
  serves a BMS's model for import tests; the replay double (AIO-424) serves Haxall's replies for the
  driver kit.

## The gate plant's physics

A design-side prototype of this plant, run against the library's rules at the pinned library and
engine on 2026-12-20, showed that first-order responses are enough only when the balances are
right and fault-free days are well controlled. Each step the plant computes:

- mixed air from the mixing balance on the outdoor air damper's actual position;
- each coil's effect from its valve's actual position and the entering air and water
  temperatures, limited by coil capacity, then fan heat of about 1 K;
- return air as the flow-weighted zone temperature;
- each zone's heat balance (gains, envelope loss, supply air at the box discharge temperature),
  box airflow from the damper's actual position and discharge air from the reheat valve's.

Each controller's own loops act on sensor readings, not true values, so a sensor fault moves the
plant as it would a building and shows up in the rules the physics points to. A fault-free day
that is poorly controlled (a zone below setpoint, a coil at capacity all afternoon) is a false
fault, fixed in the plant. Three day types (winter, shoulder, summer) set outdoor air and gains.

The plant gives the same bytes on x86-64 and Arm. Addition, subtraction, multiplication, division
and square root give the same bits on both; `exp`, `sin`, `powf` and the like come from the
system's maths library and may not. So the plant uses the plain operations only. It needs no others
(design lead, 2026-12-27): a lag is stepped as `x += dt / (tau + dt) * (u - x)`, which is stable at
every step, noise is the sum of twelve even draws less six, and the weather of a type of day is a table
by the hour with straight lines between. Its determinism test compares a run with a digest kept in
the repository, because the pull request gate does not run on Arm.

Besides the usual points, the plant exposes the active zone setpoints, each zone's heating and
cooling loop outputs, and an operating state point (Guideline 36 states 1 to 5) derived from the
commands, because fault rule gates need them. Humidity, duct pressure distribution, the water
plants and faults inside equipment are left out.

## Fault injection in v0.5.1

AIO-214 proves the first set of eight rules. Each run names its day type and fault start time,
because the rule a fault trips depends on the operating point. An expected-results file, reviewed
like code, lists every case a run must open and every expected engine refusal, and for each rule
that must stay quiet the least share of its frames it must have evaluated with its gate open. A
run fails on a missing case, an extra case, an unlisted refusal or a quiet rule that evaluated
too few frames, because a rule whose gate stayed closed or whose input was not bound is quiet
without having looked. The trial report gives that share.

A failed run is a finding, never a reason to edit the file. The file changes only in the pull
request that changes the cause (a pin, a gate, the plant), with the reason in its description.
The replay that checks the plant against the rules uses the engine's `oce-replay` library at
`ENGINE_PIN` as a dev-dependency, not a command line tool.

| Rule | Fault | Near miss that opens no case from the rule |
| --- | --- | --- |
| AHU-0039 | Fan status never proves | Proof within the delay |
| AHU-0002 | Mixed air sensor 3 to 4 K low, summer | 1.5 K low |
| AHU-0003 | Mixed air sensor 6 to 8 K high from before the morning start, winter | 4 K high |
| AHU-0016 | Heating valve output held at 15 or 30%, summer | Held at 5% |
| AHU-0030 | Outdoor air damper stuck at 40 or 60%, winter | Stuck at 25% |
| VAV-0003 | One zone's reheat output held at 40%, shoulder and winter | Held at 10% |

AHU-0028 opens beside AHU-0002 and AHU-0003, and AHU-0025 beside AHU-0016, until cases are grouped
(AIO-211, v0.10). The statistical rules VAV-0007 and VAV-0008 are not deployed in a run that must
open cases. Other rules stay for v0.6 with their own runs.

AHU-0022 left the first set (owner, 2026-12-20): nothing on the plant tripped it, and the library
lead traced that to the rule (library #327). It reports only the onset of hunting after at least two
calm hours, from about 40 to 58 minutes after the onset, and then reads no fault while the hunting
goes on. When the fixed rule is in the pinned library, its run is: two calm hours after the rule
starts, then a step in the supply air loop gain that swings the supply air temperature by 2 K or
more, with the case expected from 40 to 60 minutes after the onset, and a second run with hunting
from the start, which the fixed rule must report after its warm-up span.

- **Trial.** A per-pull-request run cannot wait the default trial, so the bench site sets a short
  one (for example two simulated days and 100 evaluated frames); a nightly run keeps the default.
- **Gates.** VAV-0003 is gated on its zone heating loop output being zero as well as on the serving
  fan: on the fan alone it opens a case in every morning warm-up (AIO-77).
- **Refusals.** In checked mode the engine refuses a frame in which a rule divides by zero. The pinned
  library guards the rules that divide by outdoor minus return air temperature, where the two can read
  equal, and VAV-0004, whose flow setpoint can be zero (library #322). So no such refusal is expected of
  these rules. RTU-0007 has no guard: it divides by a baseline that the host gives. The bench's
  checked-mode run fails if a later library edit drops a guard on a pinned rule; the library's own gate
  replays in checked mode only from library #331 (0.4.0).

## Time

- Compressed runs are in one process and in lockstep: the plant steps, the adapter updates the
  device objects, the clock moves, the node's drivers read over an in-memory BACnet segment, due
  frames run and their writes go back. Nothing waits on wall time, so two runs give the same
  trace on one host.
- Device clocks follow the bench through rusty-bacnet's `ClockReader` port.
- The real node binary runs against bench devices over UDP only in real time: in short smoke runs,
  and for days in the milestone runs of [performance-budget.md](performance-budget.md), up to the
  30 days of v0.12.
- rusty-bacnet's `LoopbackTransport` links two endpoints; the multi-device segment is a small hub
  on its public `TransportPort` trait, written in the bench. It does not exist yet: the bench of v0.2
  joins one device to the node. AIO-587 needs it first, for its test with three devices.

## The operator's day

One scripted person works one day on the simulated building, through the workspace alone (owner, 2026-12-24;
what follows is the design lead's). A release that leaves a moment of the day without a screen, or gives it one more
place to look, shows it here before a building's own operator finds it.

| Release, closing test | What the day gains |
| --- | --- |
| v0.5.2 Install (AIO-1162) | The start of the day on Now; one list with an alarm and a fault case; the case opened and its cause found; a complaint logged at phone width, its follow-up coming due; the end of the day, which is the shift note written |
| v0.6 Command (AIO-526) | The complaint answered with a temporary setpoint change that ends by itself; an override that the end of the day shows as still running |
| v0.8.1 Operate (AIO-528) | The full day decided on 2026-12-21: ten alarms, three complaints, a failed sensor and a filter change |
| v0.9 Notify (AIO-529) | A bad alarm hour with a device lost; a night in which only what may wake somebody does; a contractor's visit; the handover. Messages are counted |
| v0.11 Agents (AIO-764) | The same day twice, with the assistant off and with a scripted one on |
| v0.12 First release (AIO-765) | The whole day on the installed package |

- **Through the workspace alone.** A step that needs the API or the command line fails the test. What is
  planted (a fault, a lost device, a caller) comes from the scenario, and the person learns of it only from a page or a message.
- **Desk and phone width,** where the workspace offers the act on a phone.
- **What it writes down,** for each moment: steps (a press, a typed field), pages opened, messages received, and what was
  planted and not found. The figures of each release stand beside those before, in one file in the repository,
  and are compared moment by moment, because the total grows with the day.
- **What fails it:** a moment without a screen, or a planted problem that was not found. With the assistant on, a
  problem missed that was found with it off, or an alarm that comes later, fails too. More steps for a moment
  than the release before is a finding to explain in the pull request, not a red test.
- **No minutes.** A script does not read or hesitate, so it says nothing about how long a person takes. That needs
  people, and no release claims it.

## Layout and gate

| Part | Location | Gate |
| --- | --- | --- |
| Devices, adapter, gate plant, stand-ins, scenario runner | `bench/crates/*`, members of the main workspace, and a dev-dependency of a node crate at most | A `bench` part of `.agents/gate.sh`, every pull request. Until it exists, the Rust parts cover these crates |
| Fidelity plant host | `bench/fidelity/`, its own cargo workspace | A `bench-fidelity` part, nightly and by hand |
| Model | `bench/models/`: the address, commit and SHA-256 of the FMU, and BOPTEST's licence notice | FMUs are fetched or built, never committed |
| Haystack oracle | `bench/haystack/`: `HAXALL_PIN` (release version and ZIP SHA-256); the image is built in CI from that ZIP on a JRE pinned by digest | A `bench-haystack` part, nightly on x86-64 and Arm and by hand |

Nothing in the bench enters the node's build or its shipped binary, and nothing parses Modelica
inside Kelva.

## Not measured yet

- The speed of the Rust gate plant; at a 10 s step a simulated day is a few thousand steps, so the
  node's own frame handling sets the bench time.
- The speed of the fidelity plant. The target for the fidelity plant is at least 100 times real time, a
  7-day trial in under 2 hours. AIO-222 measures it.
- Whether the ready built FMU repeats run to run. On 2026-12-24 its description and its binary were
  read, and it was not run.
- Whether a later OpenModelica gives an FMU that initializes. The trial of 1.25.1 is the engine
  project's report and was not repeated here.
- The licence terms of the runtime inside an FMU, JModelica's or OpenModelica's: the file holds no
  licence text. The bench does not publish FMUs.

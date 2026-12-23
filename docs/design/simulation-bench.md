# Simulation bench

Design note for AIO-212, accepted by the owner on 2026-12-19, and amended on 2026-12-20 with the
gate plant's physics and the v0.5.1 fault set (AIO-213, AIO-214), and on 2026-12-20 with the
Haystack lane ([haxall-bench.md](haxall-bench.md)). The full recommendation, with the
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
  reheat, Guideline 36 hardwired points, its own baseline control), compiled to an FMI 2.0
  co-simulation FMU by the OpenModelica image the engine already pins, and stepped by a Rust
  host on the `fmi` crate. If OpenModelica cannot translate it inside the AIO-222 timebox, the
  fallback is BOPTEST's prebuilt FMU, which runs on x86-64 Linux only.
- **Closed-loop receipts.** The fidelity host can run one program revision with its outputs written
  to the plant, beside a run of the plant's own baseline control over the same windows, and write
  the receipt that the promotion check reads (sequence deployment note). A receipt holds for one
  set of parameters, and most sites tune some, so most receipts come from an integrator's own run:
  one command runs a program revision on the plant, beside the baseline, and writes the receipt
  (AIO-501). A nightly run covers the routines Kelva supports. A program for equipment the plant
  does not model cannot get a receipt; the site's waiver, with that reason, is the way then. The receipt's KPIs follow BOPTEST's definitions of energy and thermal and CO2
  discomfort, plus zone airflow shortfall and how often each override and branch acted.

## The adapter and the devices

- Each controller is its own BACnet device on rusty-bacnet: the air handler controller, each VAV
  controller and the plant controller, with their own instance numbers, object lists and units.
- The model's own control plays the field controllers' logic. A value in a priority slot above
  the controller's own becomes a model override; when every such slot is relinquished, the
  model's control takes over again. A baseline run is a run with no writes.
- Sensor faults (bias, drift, frozen value, noise, dropout) and actuator faults (stuck or floored
  positions) are injected in the adapter, so the same fault scripts run on both plants. Faults
  inside the equipment, such as a fouled coil, need the fidelity model and come after v0.10.
- Serving the gate plant as devices, and the fault script that switches faults on and off at
  simulated times, is AIO-495. A fault script names faults and times only, never a rule or an
  expected result.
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
system's maths library and may not. So the plant uses the plain operations only, or one pinned
pure Rust maths library for the others. Its determinism test compares a run with a digest kept in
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
  on its public `TransportPort` trait, written in the bench.

## Layout and gate

| Part | Location | Gate |
| --- | --- | --- |
| Devices, adapter, gate plant, stand-ins, scenario runner | `bench/crates/*`, members of the main workspace, and a dev-dependency of a node crate at most | A `bench` part of `.agents/gate.sh`, every pull request. Until it exists, the Rust parts cover these crates |
| Fidelity plant host | `bench/fidelity/`, its own cargo workspace | A `bench-fidelity` part, nightly and by hand |
| Model sources | `bench/models/`, `.mo` text with its licence notice | FMUs are build outputs keyed by source hash, never committed |
| Haystack oracle | `bench/haystack/`: `HAXALL_PIN` (release version and ZIP SHA-256); the image is built in CI from that ZIP on a JRE pinned by digest | A `bench-haystack` part, nightly on x86-64 and Arm and by hand |

Nothing in the bench enters the node's build or its shipped binary, and nothing parses Modelica
inside Kelva: OpenModelica compiles the model in its own container.

## Not measured yet

- The speed of the Rust gate plant; at a 10 s step a simulated day is a few thousand steps, so the
  node's own frame handling sets the bench time.
- The speed of the fidelity plant. The target for the fidelity plant is at least 100 times real time, a
  7-day trial in under 2 hours. AIO-222 measures it.
- Whether OpenModelica translates the test case, and whether its FMU repeats run to run.
- The licence terms of the runtime that OpenModelica puts in an exported FMU. The bench does not
  publish FMUs.

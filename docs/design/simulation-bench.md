# Simulation bench

Design note for AIO-212, accepted by the owner on 2026-12-19. The full recommendation, with the
candidates compared and the sources checked, is the bench tooling document, kept with the design
project. Built so far: the clock port (`clock` in `kelva-base`) and the first simulated BACnet device
(`bench/crates/kelva-bench-device`). The plants, the adapter and the runs are not.

The node goes into a pilot building only for the v0.6 run, so v0.1 to v0.5 are proven on this
bench. No real controller and no building management system (BMS) are used: the bench is simulation only.

## Decisions

| Decision | Follow-up issues |
| --- | --- |
| Two plants behind one adapter: a Rust gate plant on every pull request, and a Modelica Buildings FMU as the fidelity plant, nightly and by hand. | AIO-213, AIO-222, AIO-221 |
| The node reads monotonic and civil time through one clock port. A simulated clock exists only in test and bench builds. The gate check that refuses it in a release build is still to come. | AIO-244, AIO-361 |
| The bench lives in this repository under `bench/`. | AIO-74, AIO-213 |

The BOPTEST web service, its BACnet proxy and Spawn of EnergyPlus are not used for v0.2 to v0.5.
The BOPTEST worker image is pinned to x86-64, its proxy serves a whole building as one device, and
Spawn ships Linux x86-64 and Windows binaries only. BOPTEST's test case, point list and KPI
definitions are reused.

## The two plants

- **Gate plant.** One air handler and five VAV boxes with first-order zone, coil, damper and fan
  responses, written in Rust. Runs in the gate on x86-64 and 64-bit ARM Linux with no Docker,
  Python or C toolchain. It proves the node's behaviour, not the building's physics.
- **Fidelity plant.** BOPTEST's `multizone_office_simple_air` Modelica source (5-zone VAV with
  reheat, Guideline 36 hardwired points, its own baseline control), compiled to an FMI 2.0
  co-simulation FMU by the OpenModelica image the engine already pins, and stepped by a Rust
  host on the `fmi` crate. If OpenModelica cannot translate it inside the AIO-222 timebox, the
  fallback is BOPTEST's prebuilt FMU, which runs on x86-64 Linux only.

## The adapter and the devices

- Each controller is its own BACnet device on rusty-bacnet: the air handler controller, each VAV
  controller and the plant controller, with their own instance numbers, object lists and units.
- The model's own control plays the field controllers' logic. A value in a priority slot above
  the controller's own becomes a model override; when every such slot is relinquished, the
  model's control takes over again. A baseline run is a run with no writes.
- Sensor faults (bias, drift, frozen value, noise, dropout) and actuator faults (stuck or floored
  positions) are injected in the adapter, so the same fault scripts run on both plants. Faults
  inside the equipment, such as a fouled coil, need the fidelity model and come after v0.4.
- The BMS stand-in (AIO-150), the schedule controller (AIO-86) and the billing meter
  (AIO-168) sit on the same segment and the same clock.

## Time

- Compressed runs are in one process and in lockstep: the plant steps, the adapter updates the
  device objects, the clock moves, the node's drivers read over an in-memory BACnet segment, due
  frames run and their writes go back. Nothing waits on wall time, so two runs give the same
  trace on one host.
- Device clocks follow the bench through rusty-bacnet's `ClockReader` port.
- The real node binary runs against bench devices over loopback UDP only in real time, for short
  smoke runs.
- rusty-bacnet's `LoopbackTransport` links two endpoints; the multi-device segment is a small hub
  on its public `TransportPort` trait, written in the bench.

## Layout and gate

| Part | Location | Gate |
| --- | --- | --- |
| Devices, adapter, gate plant, stand-ins, scenario runner | `bench/crates/*`, members of the main workspace, and a dev-dependency of a node crate at most | A `bench` part of `.agents/gate.sh`, every pull request. Until it exists, the Rust parts cover these crates |
| Fidelity plant host | `bench/fidelity/`, its own cargo workspace | A `bench-fidelity` part, nightly and by hand |
| Model sources | `bench/models/`, `.mo` text with its licence notice | FMUs are build outputs keyed by source hash, never committed |

Nothing in the bench enters the node's build or its shipped binary, and nothing parses Modelica
inside Kelva: OpenModelica compiles the model in its own container.

## Not measured yet

- The speed of any plant. The target for the fidelity plant is at least 100 times real time, a
  7-day trial in under 2 hours. AIO-222 measures it.
- Whether OpenModelica translates the test case, and whether its FMU repeats run to run.
- The licence terms of the runtime that OpenModelica puts in an exported FMU. The bench does not
  publish FMUs.

---
section: Changed
---
- The updater note says how a list of commands from a failed build is taken into the older command ledger: one command in a slot is ending, with
  the values of both, and a record of who ended a command is never written over. A new build that ends by itself without an error no longer
  passes for one that a person has stopped, and a person's stop that leaves a value on a silent device is not undone (AIO-546).

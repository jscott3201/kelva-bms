---
section: Added
---
- Start the part that builds the engines of the fault rules again in place when it panics, hangs or ends, after a wait
  that doubles from one second. A fourth failure in ten minutes parks it, and the node goes on with every rule that
  runs. A rule whose program hung it is parked with the reason `engine_build_stalled` when it next has to start fresh
  (AIO-756).

---
section: Added
---
- After a planned stop and the next start of the node, `last_evaluated_at` of a fault rule has the exact time at which the
  rule last said `fault` or `clear`. Until now it had only what the last event says, as it still has after a loss of power or
  a kill. The event recorder stores the time as the last thing that it does, in an entry `faults.rule.stopped` of the node
  journal, which is no fault event. The log says why when a stop leaves no such entry (AIO-687).

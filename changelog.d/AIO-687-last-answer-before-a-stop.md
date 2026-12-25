---
section: Added
---
- After a planned stop of the node, the first events of a fault rule have the exact time at which the rule last said `fault` or
  `clear`, in `last_evaluated_at`. Until now that was the time of its last event, as it still is after a loss of power or a
  kill. The recorder stores the time in the node journal as the last thing that it does, in an entry `faults.rule.stopped`,
  which is no fault event. The log says why when a stop leaves no such entry (AIO-687).
